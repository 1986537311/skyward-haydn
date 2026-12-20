//! Putting a root framework back into the boot partition after an install
//! writes a new system over it. The page offers the frameworks as branches,
//! and the install runs the one chosen once the system is written.

use anyhow::{Context, Result};
use skyward_vab::Slot;
use std::path::Path;
use std::process::Command;

/// A root framework whose patch goes back into the boot partition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MagiskBranch {
    Magisk,
    MagiskAlpha,
    KitsuneMask,
    APatch,
    FolkPatch,
    Aster,
}

impl MagiskBranch {
    /// Every branch the install page offers, in order.
    pub const ALL: [MagiskBranch; 6] = [
        MagiskBranch::Magisk,
        MagiskBranch::MagiskAlpha,
        MagiskBranch::KitsuneMask,
        MagiskBranch::APatch,
        MagiskBranch::FolkPatch,
        MagiskBranch::Aster,
    ];

    /// The name as it is written in every language.
    pub const fn name(self) -> &'static str {
        match self {
            MagiskBranch::Magisk => "Magisk",
            MagiskBranch::MagiskAlpha => "Magisk Alpha",
            MagiskBranch::KitsuneMask => "Kitsune Mask",
            MagiskBranch::APatch => "APatch",
            MagiskBranch::FolkPatch => "FolkPatch",
            MagiskBranch::Aster => "Aster",
        }
    }

    /// The tag the settings keep the branch under.
    pub const fn tag(self) -> &'static str {
        match self {
            MagiskBranch::Magisk => "magisk",
            MagiskBranch::MagiskAlpha => "magisk_alpha",
            MagiskBranch::KitsuneMask => "kitsune_mask",
            MagiskBranch::APatch => "apatch",
            MagiskBranch::FolkPatch => "folkpatch",
            MagiskBranch::Aster => "aster",
        }
    }

    /// The branch kept under `tag`, none where `tag` names none of them.
    pub fn from_tag(tag: &str) -> Option<MagiskBranch> {
        MagiskBranch::ALL.into_iter().find(|branch| branch.tag() == tag)
    }

    /// Whether this branch is of Magisk's family, patched with its own
    /// boot_patch script and the APK it ships in.
    pub const fn magisk_family(self) -> bool {
        matches!(self, MagiskBranch::Magisk | MagiskBranch::MagiskAlpha | MagiskBranch::KitsuneMask)
    }
}

impl std::fmt::Display for MagiskBranch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

/// The folder the packed recovery keeps the root frameworks' patchers in.
pub const TOOLS: &str = "/skyward/tools";

/// The folder a boot image is unpacked into while it is patched.
const WORK: &str = "/skyward/run/magisk";

/// Patch the boot partition of `slot` with `branch`, reading it from and
/// writing it back to the links in `dir` (`/dev/block/by-name`). The
/// recovery's own ramdisk stays; the root framework goes into the boot's
/// own ramdisk, as the framework's patcher writes it.
pub fn patch(branch: MagiskBranch, dir: &Path, slot: Slot) -> Result<()> {
    let _ = std::fs::remove_dir_all(WORK);
    std::fs::create_dir_all(WORK).with_context(|| format!("make {WORK}"))?;
    let device = crate::image::device(dir, "boot", slot);
    let source = std::fs::read(&device).with_context(|| format!("read {}", device.display()))?;
    let boot = Path::new(WORK).join("boot.img");
    std::fs::write(&boot, &source).with_context(|| format!("write {}", boot.display()))?;
    if branch.magisk_family() {
        magisk(&boot, branch)?;
    } else {
        other(&boot, branch)?;
    }
    let patched = std::fs::read(&boot).with_context(|| format!("read {}", boot.display()))?;
    crate::image::flash_unmarked(&mut std::io::Cursor::new(&patched), patched.len() as u64, &[device], &mut |_, _| {})
        .with_context(|| format!("write {branch} back into {}", crate::image::device(dir, "boot", slot).display()))
}

/// Patch the boot image with Magisk's own boot_patch script, taken from the
/// APK the recovery packs under its tools folder: its script, its shared
/// functions and its binaries are unpacked beside `magiskboot`, and the
/// script runs over the image in place, as the framework's installer runs
/// it.
fn magisk(boot: &Path, _branch: MagiskBranch) -> Result<()> {
    let bin = Path::new(WORK).join("bin");
    std::fs::create_dir_all(&bin).with_context(|| format!("make {}", bin.display()))?;
    let apk = Path::new(TOOLS).join("Magisk.apk");
    let file = std::fs::File::open(&apk).with_context(|| format!("open {}", apk.display()))?;
    let mut zip = zip::ZipArchive::new(file).with_context(|| format!("read {}", apk.display()))?;
    // The binaries boot_patch runs, the daemon it embeds, and the two
    // scripts, taken from the APK's own folders. init-ld is the library
    // preloaded into the init the patch leaves behind.
    for (inside, out) in [
        ("lib/arm64-v8a/libmagiskboot.so", "magiskboot"),
        ("lib/arm64-v8a/libmagiskinit.so", "magiskinit"),
        ("lib/arm64-v8a/libmagisk.so", "magisk"),
        ("lib/arm64-v8a/libinit-ld.so", "init-ld"),
        ("lib/arm64-v8a/libmagiskpolicy.so", "magiskpolicy"),
        ("lib/arm64-v8a/libbusybox.so", "busybox"),
        ("assets/boot_patch.sh", "boot_patch.sh"),
        ("assets/util_functions.sh", "util_functions.sh"),
    ] {
        let mut src = zip.by_name(inside).with_context(|| format!("{inside} in {}", apk.display()))?;
        let mut dst = std::fs::File::create(bin.join(out)).with_context(|| format!("make {out}"))?;
        std::io::copy(&mut src, &mut dst).with_context(|| format!("unpack {inside}"))?;
    }
    let shown = format!("sh boot_patch.sh {}", boot.display());
    // The framework reads the partition its own files are kept on before
    // /data opens (metadata on phones that have it). The recovery has no
    // running framework to ask, so name the partition here.
    let preinit = Path::new("/dev/block/by-name/metadata").exists().then_some("metadata");
    let mut patch = Command::new("sh");
    patch
        .arg("boot_patch.sh")
        .arg(boot)
        .current_dir(&bin)
        .env("MAGISKBIN", &bin)
        // The patch is made the way the framework's own app makes it: as a
        // boot-mode patch, so the script reads the pre-init partition.
        .env("BOOTMODE", "true")
        .env("KEEPVERITY", "true")
        .env("KEEPFORCEENCRYPT", "true")
        .env("PATCHVBMETAFLAG", "false")
        .env("RECOVERYMODE", "false")
        .env("OUTFD", "1");
    if let Some(preinit) = preinit {
        patch.env("PREINITDEVICE", preinit);
    }
    let status = patch.status().with_context(|| format!("run {shown}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(anyhow::anyhow!("{shown} ended with {status}"))
    }
}

/// The other frameworks patch the boot image with a patcher of their own,
/// which the recovery packs under its tools folder as `<tag>-patch`.
fn other(boot: &Path, branch: MagiskBranch) -> Result<()> {
    let patcher = format!("{TOOLS}/{}-patch", branch.tag());
    if !Path::new(&patcher).is_file() {
        return Err(anyhow::anyhow!("the {} patcher is not packed with this recovery", branch.name()));
    }
    let shown = format!("{patcher} {}", boot.display());
    let status = Command::new(&patcher).arg(boot).current_dir(WORK).status().with_context(|| format!("run {shown}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(anyhow::anyhow!("{shown} ended with {status}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branches_round_trip_through_their_tags() {
        for branch in MagiskBranch::ALL {
            assert_eq!(MagiskBranch::from_tag(branch.tag()), Some(branch), "{}", branch.name());
        }
        assert_eq!(MagiskBranch::from_tag("magisk"), Some(MagiskBranch::Magisk));
        assert_eq!(MagiskBranch::from_tag("nonsense"), None);
    }

    #[test]
    fn every_branch_has_a_distinct_name_and_tag() {
        let names: Vec<&str> = MagiskBranch::ALL.iter().map(|b| b.name()).collect();
        let tags: Vec<&str> = MagiskBranch::ALL.iter().map(|b| b.tag()).collect();
        assert_eq!(names.len(), 6);
        assert_eq!(tags.len(), 6);
        for name in &names {
            assert_eq!(names.iter().filter(|n| *n == name).count(), 1, "{name} once");
        }
        for tag in &tags {
            assert_eq!(tags.iter().filter(|t| *t == tag).count(), 1, "{tag} once");
        }
    }

    #[test]
    fn magisk_family_is_the_three_magisk_branches() {
        for branch in MagiskBranch::ALL {
            assert_eq!(branch.magisk_family(), matches!(branch, MagiskBranch::Magisk | MagiskBranch::MagiskAlpha | MagiskBranch::KitsuneMask));
        }
    }
}
