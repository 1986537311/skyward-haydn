//! The screen lock the user asked the recovery to keep, so that the pages a
//! phone comes up on are there without a word typed: it lives beside the
//! settings on /metadata, which opens without a screen lock and is there
//! before the data partition is. Root's alone, since it opens everything
//! else, and written in the clear as the lock itself is kept by the system.

use anyhow::{Context, Result};
use skyward_block::mount;
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

const METADATA: &str = "/metadata";
const FOLDER: &str = "/metadata/skyward";
const FILE: &str = "/metadata/skyward/unlock";
/// What a write goes into first, to be moved over the file whole.
const WRITING: &str = "/metadata/skyward/unlock.new";

/// The screen lock kept, where one is: the control it answers with as it was
/// typed, which is what the user's own files open with.
pub fn read() -> Option<String> {
    match with_metadata(read_file) {
        Ok(code) => code,
        Err(e) => {
            let _ = skyward_sys::kmsg(&format!("the screen lock kept was not read: {e:#}"));
            None
        }
    }
}

fn read_file() -> Result<Option<String>> {
    match fs::read_to_string(FILE) {
        Ok(text) => {
            let code = text.trim_end_matches(['\n', '\r']);
            Ok((!code.is_empty()).then(|| code.to_string()))
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("read {FILE}")),
    }
}

/// Keep `code` for the starts to come: into a file beside its own, flushed,
/// then moved over it, root's alone and with /metadata writable only
/// meanwhile.
pub fn write(code: &str) -> Result<()> {
    with_metadata(|| skyward_block::mount::with_writable(Path::new(METADATA), || write_file(code)))
}

fn write_file(code: &str) -> Result<()> {
    fs::create_dir_all(FOLDER).with_context(|| format!("make {FOLDER}"))?;
    fs::set_permissions(FOLDER, fs::Permissions::from_mode(0o700)).with_context(|| format!("close {FOLDER}"))?;
    let mut file = File::create(WRITING).with_context(|| format!("make {WRITING}"))?;
    file.write_all(code.as_bytes()).with_context(|| format!("write {WRITING}"))?;
    file.sync_all().with_context(|| format!("write {WRITING}"))?;
    fs::set_permissions(WRITING, fs::Permissions::from_mode(0o600)).with_context(|| format!("close {WRITING}"))?;
    fs::rename(WRITING, FILE).with_context(|| format!("move {WRITING} over {FILE}"))?;
    File::open(FOLDER).and_then(|folder| folder.sync_all()).with_context(|| format!("write {FOLDER}"))
}

/// Take the kept screen lock away: none is left for the starts to come.
pub fn forget() -> Result<()> {
    with_metadata(|| {
        skyward_block::mount::with_writable(Path::new(METADATA), || {
            match fs::remove_file(FILE) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e).with_context(|| format!("remove {FILE}")),
            }?;
            // The removal goes to the disk it was written to.
            File::open(FOLDER).and_then(|folder| folder.sync_all()).with_context(|| format!("write {FOLDER}"))
        })
    })
}

/// Do `work` on /metadata, mounted read-only for the moment where it is not
/// mounted, as in fastboot, and taken away again after.
fn with_metadata<T>(work: impl FnOnce() -> Result<T>) -> Result<T> {
    let at = Path::new(METADATA);
    if mount::is_mount_point(at)? {
        return work();
    }
    mount::mount_ro(&Path::new(skyward_block::BY_NAME).join("metadata"), at)?;
    let done = work();
    mount::umount(at)?;
    done
}
