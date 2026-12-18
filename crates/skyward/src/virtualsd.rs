//! The virtual SD card the multi-system toolbox keeps in a partition of the
//! phone's own: a filesystem both systems and this recovery read and write.
//! The module the toolbox gives each system mounts it where that system
//! finds it; the recovery mounts it here, for the files of the pages.

use anyhow::{Context, Result};
use skyward_block::{mount, probe, BY_NAME};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// The partition the toolbox makes for the card.
pub const PARTITION: &str = "rannki";

/// Where the card shows while the recovery runs.
pub const POINT: &str = "/rannkiSD";

/// The card's device, whether or not the phone has one. init's ueventd makes
/// these links before it starts the recovery service: the slot's super is
/// reached by the same kind of link as the pages come up, so one look is
/// enough here as it is everywhere else.
pub fn device() -> PathBuf {
    Path::new(BY_NAME).join(PARTITION)
}

/// Mount the card at [`POINT`], read-write, if the phone has its partition;
/// none where it has no such partition. A partition that holds no filesystem
/// the recovery knows, or one that does not mount, is an error for the
/// caller to log: the recovery goes on without the card, and no page offers
/// it.
pub fn mount_card() -> Result<Option<PathBuf>> {
    let device = device();
    if !device.exists() {
        return Ok(None);
    }
    let at = Path::new(POINT);
    if mount::is_mount_point(at)? {
        return Ok(Some(at.to_path_buf()));
    }
    let filesystem = probe::filesystem(&device)?.with_context(|| format!("{} holds no filesystem the recovery knows", device.display()))?;
    fs::create_dir_all(at).with_context(|| format!("make {}", at.display()))?;
    let options = options(&filesystem);
    mount::mount(&device, at, &filesystem, &options).with_context(|| format!("mount {} on {} as {filesystem}", device.display(), at.display()))?;
    // The module that mounts the card in each system gives its root to every
    // account, and entries made on it here take the permissions of the folder
    // they go into: the root carries them so that both systems write what the
    // recovery writes. The filesystems that keep no owners take theirs from
    // the mount options, and leave this to fail; the card is mounted either
    // way, and what cannot be opened to every account is left as it is.
    let _ = fs::set_permissions(at, fs::Permissions::from_mode(0o777));
    Ok(Some(at.to_path_buf()))
}

/// Give the card back before the phone restarts, so the system that mounts it
/// next finds it as it was left. Whatever still holds it open is let go of
/// it at once, and its journal is replayed by the next mount.
pub fn unmount_card() -> Result<()> {
    let at = Path::new(POINT);
    if !mount::is_mount_point(at)? {
        return Ok(());
    }
    match mount::umount(at) {
        Ok(()) => Ok(()),
        Err(e) => mount::umount_detach(at).with_context(|| format!("give {} back after it did not unmount: {e:#}", at.display())),
    }
}

/// How the card's filesystem is mounted: names as the drive keeps them, for
/// the filesystems that translate them, and the owner every account has on
/// the ones that keep none of their own.
fn options(filesystem: &str) -> Vec<String> {
    let own = match filesystem {
        "vfat" => "utf8,uid=0,gid=0,umask=000",
        "exfat" | "ntfs3" => "iocharset=utf8,uid=0,gid=0,umask=000",
        _ => "",
    };
    let mut options = vec!["rw".to_string()];
    if !own.is_empty() {
        options.push(own.to_string());
    }
    options
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_is_looked_for_where_the_phones_partitions_are_named() {
        assert_eq!(device(), Path::new("/dev/block/by-name/rannki"));
        assert_eq!(POINT, "/rannkiSD");
    }

    #[test]
    fn the_filesystems_that_translate_names_are_told_how() {
        assert_eq!(options("ext4"), ["rw"]);
        assert_eq!(options("f2fs"), ["rw"]);
        assert_eq!(options("vfat"), ["rw", "utf8,uid=0,gid=0,umask=000"]);
        assert_eq!(options("exfat"), ["rw", "iocharset=utf8,uid=0,gid=0,umask=000"], "a card formatted for a computer");
    }
}
