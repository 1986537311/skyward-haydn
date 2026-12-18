//! The phone's key service the older way, as a hardware service reached over
//! the hardware driver. A phone whose key service is built for the newer
//! interface still serves the same key blobs; this reads what it says in the
//! layout the hardware driver copies between processes, where every structure
//! is carried as a buffer and the addresses inside it are rewritten.

use crate::token::Token;
use anyhow::{bail, Context, Result};
use skyward_binder::driver::{Binder, Handle};
use skyward_binder::hidl::{self, Answer, Message};
use std::fmt;

/// The service, by the interface it serves under, newest first.
const SERVICES: [(&str, i32); 2] = [
    ("android.hardware.keymaster@4.1::IKeymasterDevice", 41),
    ("android.hardware.keymaster@4.0::IKeymasterDevice", 40),
];
/// The interface the methods this program calls are declared on. A
/// service of a newer version serves these through the older interface
/// they came with; called by the newer name, the newer service turns a
/// method of the older one away.
const CALLS: &str = "android.hardware.keymaster@4.0::IKeymasterDevice";
const INSTANCE: &str = "default";

/// The methods, as the hardware interface numbers them.
const GET_HARDWARE_INFO: u32 = 1;
const GET_KEY_CHARACTERISTICS: u32 = 9;
const EXPORT_KEY: u32 = 10;
const UPGRADE_KEY: u32 = 12;
const BEGIN: u32 = 16;
const UPDATE: u32 = 17;
const FINISH: u32 = 18;
const ABORT: u32 = 19;

/// How the key is to be used, and in what form it comes out.
const PURPOSE_DECRYPT: u32 = 1;
const KEY_FORMAT_RAW: u32 = 3;

/// The key was made under another build of the firmware and has to be
/// renewed before it will be used.
const KEY_REQUIRES_UPGRADE: i32 = -62;

/// Which kind of value follows a tag, and where in a parameter it sits.
const TAG_KIND: u32 = 0xF000_0000;
const KIND_ULONG: u32 = 0x5000_0000;
const KIND_DATE: u32 = 0x6000_0000;
const KIND_BOOL: u32 = 0x7000_0000;
const KIND_BIGNUM: u32 = 0x8000_0000;
const KIND_BYTES: u32 = 0x9000_0000;
const KIND_ULONG_REP: u32 = 0xA000_0000;

/// The tags this program hands the service.
const TAG_BLOCK_MODE: u32 = 0x2000_0004;
const TAG_PADDING: u32 = 0x2000_0006;
const TAG_MAC_LENGTH: u32 = 0x3000_03EB;
const TAG_APPLICATION_ID: u32 = 0x9000_0259;
const TAG_NONCE: u32 = 0x9000_03E9;

const BLOCK_MODE_GCM: u32 = 32;
const PADDING_NONE: u32 = 1;

/// How Keystore 2 marks a key blob it stores for an older key service:
/// seven bytes of magic and one saying whether the key came from the
/// software implementation. The older service wants what follows.
const KS2_MAGIC: &[u8] = b"pKMblob";
const KS2_PREFIX: usize = 8;

/// The key blob an older key service will take from one Keystore 2
/// stored. Blobs written before Keystore 2 marked them carry no prefix and
/// are used as they are.
fn unprefixed(blob: &[u8]) -> Result<&[u8]> {
    if blob.len() >= KS2_PREFIX && blob[..KS2_MAGIC.len()] == *KS2_MAGIC {
        match blob[KS2_MAGIC.len()] {
            0 => return Ok(&blob[KS2_PREFIX..]),
            1 => bail!("the key belongs to the software key service, which an older key service cannot use"),
            _ => {}
        }
    }
    Ok(blob)
}

/// The fixed part of each structure, in the layout the generated code
/// gives it: a parameter is its tag, the value named by the tag, and the
/// address and length of its bytes; an auth token is its five numbers and
/// the address and length of its signature.
const PARAMETER_BYTES: usize = 32;
const AUTH_TOKEN_BYTES: usize = 56;
const VERIFICATION_TOKEN_BYTES: usize = 56;
const CHARACTERISTICS_BYTES: usize = 32;

const PARAMETER_BLOB: usize = 16;
const AUTH_TOKEN_MAC: usize = 40;
const VERIFICATION_TOKEN_PARAMETERS: usize = 16;
const VERIFICATION_TOKEN_MAC: usize = 40;

/// What the key service says about itself.
pub struct Hardware {
    pub version: i32,
    pub security_level: i32,
    pub name: String,
    pub author: String,
}

/// The key service, as this program talks to it over the hardware driver.
pub struct Keymaster<'a> {
    device: Handle<'a>,
    interface: &'static str,
    version: i32,
}

/// A refusal with an error number the service gave, kept so that a key
/// made for another build can be renewed and tried again.
#[derive(Debug)]
pub struct Refusal(pub i32);

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the key service answered {}", self.0)
    }
}

impl std::error::Error for Refusal {}

/// The refusal number in an error, where it came from the key service.
pub fn refusal_code(e: &anyhow::Error) -> Option<i32> {
    e.chain().find_map(|cause| cause.downcast_ref::<Refusal>()).map(|r| r.0)
}

impl<'a> Keymaster<'a> {
    /// Reach the running key service, newest interface first.
    pub fn open(binder: &'a Binder) -> Result<Keymaster<'a>> {
        for (interface, version) in SERVICES {
            if let Some(device) = hidl::find(binder, interface, INSTANCE)? {
                return Ok(Keymaster { device, interface: CALLS, version });
            }
        }
        bail!("the phone's key service of the older kind is not running; it has to be started first")
    }

    /// What the service says about the hardware that holds the keys.
    pub fn hardware(&self) -> Result<Hardware> {
        let reply = self.device.transact(GET_HARDWARE_INFO, &Message::call(self.interface)).context("ask the key service about itself")?;
        let mut read = Answer::new(reply.bytes());
        read.status().context("ask the key service about itself")?;
        let security_level = read.i32().context("read the security level of the key hardware")?;
        let name = string(&mut read).context("read the name of the key hardware")?;
        let author = string(&mut read).context("read who made the key hardware")?;
        Ok(Hardware { version: self.version, security_level, name, author })
    }

    /// Open a decryption on a key the secure world holds. The key itself
    /// never leaves it; what is returned is the handle of the operation.
    fn begin(&self, key_blob: &[u8], app_id: &[u8], nonce: &[u8], note: Option<&Token>) -> Result<u64> {
        let key_blob = unprefixed(key_blob)?;
        let mut call = Message::call(self.interface);
        call.u32(PURPOSE_DECRYPT);
        call.bytes(key_blob);
        parameters(&mut call, &gcm_parameters(app_id, nonce));
        auth_token(&mut call, note);
        let reply = self.device.transact(BEGIN, &call).context("start a decryption")?;
        let mut read = Answer::new(reply.bytes());
        read.status().context("start a decryption")?;
        let code = read.i32().context("read how the key service took the start of the decryption")?;
        if code != 0 {
            return Err(anyhow::Error::new(Refusal(code)).context("start a decryption"));
        }
        // The service may return parameters for the operation, each with
        // its own blob. They are not needed here, but they lie before the
        // handle the operation is used through.
        skip_parameters(&mut read).context("read what the key service answered")?;
        read.u64().context("read the handle of the decryption")
    }

    fn update(&self, operation: u64, input: &[u8]) -> Result<Vec<u8>> {
        let mut call = Message::call(self.interface);
        call.u64(operation);
        parameters(&mut call, &[]);
        call.bytes(input);
        auth_token(&mut call, None);
        verification_token(&mut call);
        let reply = self.device.transact(UPDATE, &call).context("feed the decryption")?;
        let mut read = Answer::new(reply.bytes());
        read.status().context("feed the decryption")?;
        let code = read.i32().context("read how the key service took the input")?;
        if code != 0 {
            return Err(anyhow::Error::new(Refusal(code)).context("feed the decryption"));
        }
        read.i32().context("read how much of the input the key service took")?;
        skip_parameters(&mut read).context("read what the key service answered")?;
        bytes(&mut read).context("read what the decryption gave back")
    }

    fn finish(&self, operation: u64) -> Result<Vec<u8>> {
        let mut call = Message::call(self.interface);
        call.u64(operation);
        parameters(&mut call, &[]);
        call.bytes(&[]);
        call.bytes(&[]);
        auth_token(&mut call, None);
        verification_token(&mut call);
        let reply = self.device.transact(FINISH, &call).context("close the decryption")?;
        let mut read = Answer::new(reply.bytes());
        read.status().context("close the decryption")?;
        let code = read.i32().context("read how the key service took the end of the decryption")?;
        if code != 0 {
            return Err(anyhow::Error::new(Refusal(code)).context("close the decryption"));
        }
        skip_parameters(&mut read).context("read what the key service answered")?;
        bytes(&mut read).context("read what the decryption ended with")
    }

    fn abort(&self, operation: u64) -> Result<()> {
        let mut call = Message::call(self.interface);
        call.u64(operation);
        let reply = self.device.transact(ABORT, &call).context("drop the decryption")?;
        let mut read = Answer::new(reply.bytes());
        read.status().context("drop the decryption")?;
        let code = read.i32().context("read how the key service took dropping the decryption")?;
        if code != 0 {
            return Err(anyhow::Error::new(Refusal(code)).context("drop the decryption"));
        }
        Ok(())
    }

    /// Undo an AES-GCM encryption the key service did with `key_blob`.
    pub fn gcm_decrypt(&self, key_blob: &[u8], app_id: &[u8], nonce: &[u8], body: &[u8], note: Option<&Token>) -> Result<Vec<u8>> {
        let operation = match self.begin(key_blob, app_id, nonce, note) {
            Ok(operation) => operation,
            Err(e) if refusal_code(&e) == Some(KEY_REQUIRES_UPGRADE) => {
                let renewed = self.upgrade(key_blob, &gcm_parameters(app_id, nonce)).context("renew the key for the firmware running now")?;
                self.begin(&renewed, app_id, nonce, note)?
            }
            Err(e) => return Err(e),
        };
        let mut out = self.update(operation, body)?;
        out.extend_from_slice(&self.finish(operation)?);
        Ok(out)
    }

    /// Whether the secure world will unwrap the key at all: a decryption is
    /// opened on it under a nonce of nothing and dropped again.
    pub fn usable(&self, key_blob: &[u8], app_id: &[u8]) -> Result<()> {
        let operation = self.begin(key_blob, app_id, &[0; 12], None)?;
        self.abort(operation)
    }

    /// What the key service says a key may be used for.
    pub fn authorizations(&self, key_blob: &[u8], app_id: &[u8]) -> Result<Vec<(i32, i64)>> {
        let key_blob = unprefixed(key_blob)?;
        let mut call = Message::call(self.interface);
        call.bytes(key_blob);
        call.bytes(app_id);
        call.bytes(&[]);
        let reply = self.device.transact(GET_KEY_CHARACTERISTICS, &call).context("ask what the key may be used for")?;
        let mut read = Answer::new(reply.bytes());
        read.status().context("ask what the key may be used for")?;
        let code = read.i32().context("read how the key service took the question")?;
        if code != 0 {
            return Err(anyhow::Error::new(Refusal(code)).context("ask what the key may be used for"));
        }
        characteristics(&mut read)
    }

    /// Turn a key of the storage hardware into the form it takes for this
    /// start of the phone. The older service exports the key rather than
    /// converting it in place.
    pub fn ephemeral_storage_key(&self, key: &[u8]) -> Result<Vec<u8>> {
        match self.export(key) {
            Err(e) if refusal_code(&e) == Some(KEY_REQUIRES_UPGRADE) => {
                let renewed = self.upgrade(key, &[]).context("renew the storage key for the firmware running now")?;
                self.export(&renewed)
            }
            converted => converted,
        }
    }

    fn export(&self, key: &[u8]) -> Result<Vec<u8>> {
        let key = unprefixed(key)?;
        let mut call = Message::call(self.interface);
        call.u32(KEY_FORMAT_RAW);
        call.bytes(key);
        call.bytes(&[]);
        call.bytes(&[]);
        let reply = self.device.transact(EXPORT_KEY, &call).context("make a storage key for this start")?;
        let mut read = Answer::new(reply.bytes());
        read.status().context("make a storage key for this start")?;
        let code = read.i32().context("read how the key service took exporting the key")?;
        if code != 0 {
            return Err(anyhow::Error::new(Refusal(code)).context("make a storage key for this start"));
        }
        bytes(&mut read).context("read the storage key")
    }

    fn upgrade(&self, key: &[u8], params: &[Parameter]) -> Result<Vec<u8>> {
        let key = unprefixed(key)?;
        let mut call = Message::call(self.interface);
        call.bytes(key);
        parameters(&mut call, params);
        let reply = self.device.transact(UPGRADE_KEY, &call).context("renew the key")?;
        let mut read = Answer::new(reply.bytes());
        read.status().context("renew the key")?;
        let code = read.i32().context("read how the key service took renewing the key")?;
        if code != 0 {
            return Err(anyhow::Error::new(Refusal(code)).context("renew the key"));
        }
        bytes(&mut read).context("read the renewed key")
    }
}

/// A value that goes beside its tag, and the bytes a parameter carries
/// where its tag says it carries bytes.
struct Parameter {
    tag: u32,
    value: u64,
    blob: Vec<u8>,
}

impl Parameter {
    fn new(tag: u32, value: u64) -> Parameter {
        Parameter { tag, value, blob: Vec::new() }
    }

    fn bytes(tag: u32, blob: &[u8]) -> Parameter {
        Parameter { tag, value: 0, blob: blob.to_vec() }
    }

    /// The parameter as the fixed-size structure the generated code sends,
    /// with the address of its bytes left at nothing for the driver to fill
    /// in.
    fn fixed(&self) -> [u8; PARAMETER_BYTES] {
        let mut out = [0; PARAMETER_BYTES];
        out[0..4].copy_from_slice(&self.tag.to_le_bytes());
        match self.tag & TAG_KIND {
            KIND_ULONG | KIND_ULONG_REP | KIND_DATE => out[8..16].copy_from_slice(&self.value.to_le_bytes()),
            KIND_BOOL => out[8] = 1,
            KIND_BYTES | KIND_BIGNUM => {}
            _ => out[8..12].copy_from_slice(&(self.value as u32).to_le_bytes()),
        }
        out[PARAMETER_BLOB + 8..PARAMETER_BLOB + 16].copy_from_slice(&(self.blob.len() as u64).to_le_bytes());
        out
    }
}

/// The parameters that say how an AES-GCM key is to be used, bound, and
/// nonced, in the order Android hands them over. The purpose is not among
/// them: the older service takes it as the call's own argument and turns
/// the call away when it is repeated as a parameter, though the newer
/// interface that Android's key storage speaks carries it as one.
fn gcm_parameters(app_id: &[u8], nonce: &[u8]) -> Vec<Parameter> {
    let mut out = vec![
        Parameter::new(TAG_BLOCK_MODE, BLOCK_MODE_GCM as u64),
        Parameter::new(TAG_PADDING, PADDING_NONE as u64),
        Parameter::new(TAG_MAC_LENGTH, 128),
    ];
    if !app_id.is_empty() {
        out.push(Parameter::bytes(TAG_APPLICATION_ID, app_id));
    }
    out.push(Parameter::bytes(TAG_NONCE, nonce));
    out
}

/// Write a parameter vector into `call`: its header, its elements, and each
/// element's bytes, the way the generated code writes a `vec<KeyParameter>`.
fn parameters(call: &mut Message, params: &[Parameter]) {
    let mut header = [0; 16];
    header[8..16].copy_from_slice(&(params.len() as u64).to_le_bytes());
    let vector = call.buffer(&header, None);
    let mut elements = vec![0; params.len() * PARAMETER_BYTES];
    for (i, parameter) in params.iter().enumerate() {
        let fixed = parameter.fixed();
        elements[i * PARAMETER_BYTES..(i + 1) * PARAMETER_BYTES].copy_from_slice(&fixed);
    }
    let array = call.buffer(&elements, Some((vector, 0)));
    for (i, parameter) in params.iter().enumerate() {
        call.buffer(&parameter.blob, Some((array, i * PARAMETER_BYTES + PARAMETER_BLOB)));
    }
}

/// Write an authentication token as the older interface takes it: its
/// numbers in this machine's order, and its signature as a vector.
fn auth_token(call: &mut Message, note: Option<&Token>) {
    let mut fixed = [0; AUTH_TOKEN_BYTES];
    let (challenge, user, authenticator, kind, timestamp, mac) = match note {
        Some(note) => (note.challenge as u64, note.user as u64, note.authenticator as u64, note.kind as u32, note.when as u64, note.mac.as_slice()),
        None => (0, 0, 0, 0, 0, &[][..]),
    };
    fixed[0..8].copy_from_slice(&challenge.to_le_bytes());
    fixed[8..16].copy_from_slice(&user.to_le_bytes());
    fixed[16..24].copy_from_slice(&authenticator.to_le_bytes());
    fixed[24..28].copy_from_slice(&kind.to_le_bytes());
    fixed[32..40].copy_from_slice(&timestamp.to_le_bytes());
    fixed[AUTH_TOKEN_MAC + 8..AUTH_TOKEN_MAC + 16].copy_from_slice(&(mac.len() as u64).to_le_bytes());
    let token = call.buffer(&fixed, None);
    call.buffer(mac, Some((token, AUTH_TOKEN_MAC)));
}

/// A verification token is only used between secure components; the
/// recovery has none to give, so it gives the empty one.
fn verification_token(call: &mut Message) {
    let mut fixed = [0; VERIFICATION_TOKEN_BYTES];
    fixed[VERIFICATION_TOKEN_PARAMETERS + 8..VERIFICATION_TOKEN_PARAMETERS + 16].copy_from_slice(&0u64.to_le_bytes());
    fixed[VERIFICATION_TOKEN_MAC + 8..VERIFICATION_TOKEN_MAC + 16].copy_from_slice(&0u64.to_le_bytes());
    let token = call.buffer(&fixed, None);
    call.buffer(&[], Some((token, VERIFICATION_TOKEN_PARAMETERS)));
    call.buffer(&[], Some((token, VERIFICATION_TOKEN_MAC)));
}

/// Read a vector result: its header, then its bytes.
fn bytes(read: &mut Answer) -> Result<Vec<u8>> {
    let header = read.pointed().context("read the header of a result")?;
    let count = count(header)?;
    let data = read.pointed().context("read what the result holds")?;
    if data.len() < count {
        bail!("the key service answered {count} bytes in a buffer of {}", data.len());
    }
    Ok(data[..count].to_vec())
}

/// Skip a vector of parameters, with the bytes each parameter carries.
fn skip_parameters(read: &mut Answer) -> Result<()> {
    let header = read.pointed().context("read the header of the parameters")?;
    let count = count(header)?;
    let _ = read.pointed().context("read the parameters")?;
    for _ in 0..count {
        let _ = read.pointed().context("read the bytes a parameter carries")?;
    }
    Ok(())
}

/// Read what the key service says a key may be used for: two lists, one
/// enforced by the software around the key and one by the secure world.
fn characteristics(read: &mut Answer) -> Result<Vec<(i32, i64)>> {
    let fixed = read.pointed().context("read what the key service says about the key")?;
    if fixed.len() < CHARACTERISTICS_BYTES {
        bail!("the key service answered {} bytes of key characteristics", fixed.len());
    }
    let software = count(&fixed[0..16])?;
    let hardware = count(&fixed[16..32])?;
    let mut out = Vec::new();
    let software_at = read.pointed().context("read the parameters the software enforces")?;
    read_parameters(&mut out, software_at, software, read)?;
    let hardware_at = read.pointed().context("read the parameters the secure world enforces")?;
    read_parameters(&mut out, hardware_at, hardware, read)?;
    Ok(out)
}

/// Read the fixed part of `count` parameters, and the bytes each carries,
/// and add what they say to `out`.
fn read_parameters(out: &mut Vec<(i32, i64)>, fixed: &[u8], count: usize, read: &mut Answer) -> Result<()> {
    for i in 0..count {
        let at = i * PARAMETER_BYTES;
        if at + PARAMETER_BYTES > fixed.len() {
            bail!("the key service answered a list of {count} parameters short of its end");
        }
        let parameter = &fixed[at..at + PARAMETER_BYTES];
        let tag = u32::from_le_bytes(parameter[0..4].try_into().expect("four bytes"));
        // Every parameter carries a blob, even when the tag says the value
        // is one of its numbers and the blob is empty.
        let blob = read.pointed().context("read the bytes a parameter carries")?;
        let value = match tag & TAG_KIND {
            KIND_ULONG | KIND_ULONG_REP | KIND_DATE => u64::from_le_bytes(parameter[8..16].try_into().expect("eight bytes")) as i64,
            KIND_BYTES | KIND_BIGNUM => blob.len() as i64,
            KIND_BOOL => parameter[8] as i64,
            _ => u32::from_le_bytes(parameter[8..12].try_into().expect("four bytes")) as i64,
        };
        out.push((tag as i32, value));
    }
    Ok(())
}

/// Read a string result: its header, then its bytes.
fn string(read: &mut Answer) -> Result<String> {
    let header = read.pointed().context("read a string's header")?;
    let count = count(header)?;
    let data = read.pointed().context("read a string")?;
    if data.len() < count {
        bail!("a string of {count} bytes came in a buffer of {}", data.len());
    }
    Ok(String::from_utf8_lossy(&data[..count]).trim_end_matches('\0').to_string())
}

fn count(header: &[u8]) -> Result<usize> {
    if header.len() < 16 {
        bail!("a vector's header is {} bytes, not 16", header.len());
    }
    // The count is a 32-bit field; the byte after it says whether the
    // holder owns the bytes, and is not part of the count.
    let count = u32::from_le_bytes(header[8..12].try_into().expect("four bytes"));
    Ok(count as usize)
}

