//! The A/B slot metadata the bootloader keeps, in the places the older HIDL
//! boot controls use:
//!
//! - Qualcomm's boot control marks the active slot in the GPT attributes
//!   of the A/B partitions. The boot flags are in the byte at offset 54 of
//!   a GPT entry (bits 48-55 of the attributes field); bit 2 is
//!   `SLOT_ACTIVE`.
//! - AOSP's default boot control keeps a `bootloader_control` block at the
//!   start of the A/B area of `/misc`, with a priority for each slot; the
//!   highest priority is the slot it starts next.
//!
//! The older HIDL boot control (`android.hardware.boot@1.1` and earlier)
//! can say which slot the phone runs from and can choose the slot that
//! starts next, but has no call that reads the next slot. So it is read
//! from whichever of those the phone keeps.

use crate::Slot;

/// The block device the bootloader's A/B metadata lives on.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub const MISC: &str = "/dev/block/by-name/misc";
/// Where `bootloader_message_ab.slot_suffix` sits in `/misc`.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub const OFFSET: u64 = 2048;
/// The size of `bootloader_control`.
pub const SIZE: usize = 32;

/// The A/B partitions whose GPT entries name the active slot, and where the
/// boot flags sit in an entry.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub const BOOT_A: &str = "/dev/block/by-name/boot_a";
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub const FALLBACK_BOOT_A: &str = "/dev/block/bootdevice/by-name/boot_a";
const GPT_ENTRY_SIZE: usize = 128;
const GPT_ATTRS_BYTE: usize = 54;
const GPT_NAME_AT: usize = 56;
const GPT_ACTIVE: u8 = 0x04;
const GPT_HEADER_SIZE: usize = 92;

/// Which slot the bootloader starts next, from the GPT entries of boot_a
/// and boot_b. `disk` starts at LBA 0 of the disk that holds them. Reads a
/// 4 KiB-sector GPT, then a 512-byte-sector one; returns `None` when no
/// active flag is set on exactly one of the two boot partitions.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn gpt_active(disk: &[u8]) -> Option<Slot> {
    gpt_active_at(disk, 4096).or_else(|| gpt_active_at(disk, 512))
}

fn gpt_active_at(disk: &[u8], sector: usize) -> Option<Slot> {
    let hdr_at = sector;
    if disk.len() < hdr_at + GPT_HEADER_SIZE || &disk[hdr_at..hdr_at + 8] != b"EFI PART" {
        return None;
    }
    let entry_lba = u64::from_le_bytes(disk[hdr_at + 72..hdr_at + 80].try_into().ok()?);
    let count = u32::from_le_bytes(disk[hdr_at + 80..hdr_at + 84].try_into().ok()?);
    let entry_size = u32::from_le_bytes(disk[hdr_at + 84..hdr_at + 88].try_into().ok()?);
    if entry_size < GPT_ENTRY_SIZE as u32 || count == 0 || count > 1024 {
        return None;
    }
    let entries_at = usize::try_from(entry_lba).ok()?.checked_mul(sector)?;
    let mut active = [None; 2];
    for i in 0..count as usize {
        let at = entries_at.checked_add(i.checked_mul(entry_size as usize)?)?;
        if at + GPT_ENTRY_SIZE > disk.len() {
            break;
        }
        let entry = &disk[at..at + GPT_ENTRY_SIZE];
        let name = entry[GPT_NAME_AT..].chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).take_while(|&c| c != 0).collect::<Vec<_>>();
        let Some(name) = String::from_utf16(&name).ok() else { continue };
        if let Some(slot) = match name.as_str() {
            "boot_a" => Some(Slot::A),
            "boot_b" => Some(Slot::B),
            _ => None,
        } {
            active[slot.number() as usize] = Some(entry[GPT_ATTRS_BYTE] & GPT_ACTIVE != 0);
        }
    }
    match active {
        [Some(true), Some(false)] => Some(Slot::A),
        [Some(false), Some(true)] => Some(Slot::B),
        _ => None,
    }
}

/// The slot the GPT says starts next, read from the disk that holds
/// `/dev/block/by-name/boot_a`.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn read_gpt_active() -> Option<Slot> {
    let part = std::fs::canonicalize(BOOT_A).or_else(|_| std::fs::canonicalize(FALLBACK_BOOT_A)).ok()?;
    let name = part.file_name()?.to_str()?;
    let disk_name = std::fs::canonicalize(format!("/sys/class/block/{name}"))
        .ok()
        .and_then(|p| p.parent().and_then(|d| d.file_name()).and_then(|n| n.to_str()).map(str::to_owned))
        .unwrap_or_else(|| name.trim_end_matches(|c: char| c.is_ascii_digit()).to_owned());
    let disk = std::path::Path::new("/dev/block").join(disk_name);
    let mut file = std::fs::File::open(disk).ok()?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut got = 0;
    while got < buf.len() {
        match std::io::Read::read(&mut file, &mut buf[got..]) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(_) => return None,
        }
    }
    buf.truncate(got);
    gpt_active(&buf)
}

const MAGIC: u32 = 0x4241_4342;
const VERSION: u8 = 1;
const CRC_AT: usize = 28;
const SLOTS_AT: usize = 12;

/// Which slot the bootloader starts next, from a `bootloader_control`
/// block, with `current` as the answer when no slot has a higher priority.
/// Returns `None` when the block is not one the bootloader wrote (wrong
/// magic, version, CRC or slot count), so the caller can fall back to the
/// slot the phone runs from.
pub fn active(bytes: &[u8], current: Slot) -> Option<Slot> {
    if bytes.len() < SIZE {
        return None;
    }
    let bytes = &bytes[..SIZE];
    let magic = u32::from_le_bytes(bytes[4..8].try_into().ok()?);
    if magic != MAGIC || bytes[8] != VERSION {
        return None;
    }
    let crc = u32::from_le_bytes(bytes[CRC_AT..CRC_AT + 4].try_into().ok()?);
    if crc != crc32(&bytes[..CRC_AT]) {
        return None;
    }
    // `nb_slot` is the low three bits of the byte after the version; the
    // rest of that byte belongs to other fields. Only A/B is supported.
    let slots = bytes[9] & 0x7;
    if slots != 2 {
        return None;
    }
    let priority = |slot: Slot| -> u8 {
        let at = SLOTS_AT + slot.number() as usize * 2;
        // The low nibble is the slot's priority; 0 is unbootable, 15 is
        // highest.
        bytes[at] & 0x0f
    };
    let mut next = current;
    let mut best = priority(current);
    for slot in [Slot::A, Slot::B] {
        let p = priority(slot);
        if p > best {
            best = p;
            next = slot;
        }
    }
    Some(next)
}

/// CRC-32 (IEEE 802.3), as the bootloader stores it in little-endian.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(priorities: [u8; 2], slots: u8) -> [u8; SIZE] {
        let mut bytes = [0u8; SIZE];
        bytes[..4].copy_from_slice(b"_b\0\0");
        bytes[4..8].copy_from_slice(&MAGIC.to_le_bytes());
        bytes[8] = VERSION;
        bytes[9] = slots & 0x7;
        for (at, priority) in priorities.into_iter().enumerate() {
            bytes[SLOTS_AT + at * 2] = priority & 0x0f;
        }
        let crc = crc32(&bytes[..CRC_AT]);
        bytes[CRC_AT..].copy_from_slice(&crc.to_le_bytes());
        bytes
    }

    #[test]
    fn the_slot_with_the_highest_priority_starts_next() {
        // Slot A holds the highest priority, B (the running slot) lower.
        assert_eq!(active(&block([15, 7], 2), Slot::B), Some(Slot::A));
        // And the other way around.
        assert_eq!(active(&block([7, 15], 2), Slot::A), Some(Slot::B));
        // With both at the same priority the running slot is the answer.
        assert_eq!(active(&block([7, 7], 2), Slot::B), Some(Slot::B));
    }

    #[test]
    fn a_block_the_bootloader_did_not_write_is_not_read() {
        let good = block([7, 15], 2);
        assert_eq!(active(&good, Slot::A), Some(Slot::B));

        let mut bad_magic = good;
        bad_magic[4] ^= 0xff;
        assert_eq!(active(&bad_magic, Slot::A), None);

        let mut bad_version = good;
        bad_version[8] = 2;
        assert_eq!(active(&bad_version, Slot::A), None);

        let mut bad_crc = good;
        bad_crc[SLOTS_AT] ^= 0x0f;
        assert_eq!(active(&bad_crc, Slot::A), None);

        let mut wrong_count = good;
        wrong_count[9] = 3;
        let crc = crc32(&wrong_count[..CRC_AT]);
        wrong_count[CRC_AT..].copy_from_slice(&crc.to_le_bytes());
        assert_eq!(active(&wrong_count, Slot::A), None);

        assert_eq!(active(&good[..SIZE - 1], Slot::A), None);
    }

    fn gpt(sector: usize, active: [bool; 2]) -> Vec<u8> {
        let mut disk = vec![0u8; sector * 4];
        let header = &mut disk[sector..sector + GPT_HEADER_SIZE];
        header[..8].copy_from_slice(b"EFI PART");
        header[72..80].copy_from_slice(&2u64.to_le_bytes());
        header[80..84].copy_from_slice(&2u32.to_le_bytes());
        header[84..88].copy_from_slice(&(GPT_ENTRY_SIZE as u32).to_le_bytes());
        for (i, (name, on)) in [("boot_a", active[0]), ("boot_b", active[1])].into_iter().enumerate() {
            let entry = &mut disk[2 * sector + i * GPT_ENTRY_SIZE..2 * sector + (i + 1) * GPT_ENTRY_SIZE];
            for (j, ch) in name.encode_utf16().enumerate() {
                entry[GPT_NAME_AT + j * 2..GPT_NAME_AT + j * 2 + 2].copy_from_slice(&ch.to_le_bytes());
            }
            entry[GPT_ATTRS_BYTE] = if on { 0x3f } else { 0x00 };
        }
        disk
    }

    #[test]
    fn the_gpt_boot_flags_name_the_slot_that_starts_next() {
        assert_eq!(gpt_active(&gpt(4096, [false, true])), Some(Slot::B));
        assert_eq!(gpt_active(&gpt(4096, [true, false])), Some(Slot::A));
        assert_eq!(gpt_active(&gpt(512, [true, false])), Some(Slot::A));
        assert_eq!(gpt_active(&gpt(4096, [false, false])), None);
        assert_eq!(gpt_active(&gpt(4096, [true, true])), None);
        assert_eq!(gpt_active(&[0u8; 8192]), None);
    }
}
