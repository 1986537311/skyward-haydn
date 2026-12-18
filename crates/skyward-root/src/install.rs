//! Putting a module into the store from the zip it comes in, as the
//! installers of the solutions do it: what the zip holds unpacked into the
//! staging area beside the store, the files given the bits, the owner and the
//! label of the system's own, the script the module brings run in it, and
//! then the module put in place of the one it replaces.

use crate::module::{self, PROP};
use crate::perm;
use crate::script::{LEGACY, SCRIPT};
use crate::{Installed, Stopped};
use anyhow::{bail, ensure, Context, Result};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use zip::ZipArchive;

/// What the page following an install is told as it goes: the files
/// unpacked so far, of how many the zip holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    Unpacked { done: u64, total: u64 },
}

/// A module being put in place, as the script that puts it there sees it.
pub struct Running<'a> {
    /// Where it is unpacked, which the script sees as `MODPATH`.
    pub dir: &'a Path,
    pub id: &'a str,
    /// What its `module.prop` says it is, which its script reads as
    /// `MODNAME` and `MODAUTH`.
    pub name: &'a str,
    pub author: Option<&'a str>,
    /// The zip it came from.
    pub zip: &'a Path,
    /// The folder the script works in, which it sees as `TMPDIR`.
    pub tmp: &'a Path,
    /// The module brings `install.sh` and not `customize.sh`.
    pub legacy: bool,
    /// What the phone's system runs, for the variables its scripts read.
    pub installed: Option<&'a Installed>,
}

/// What runs the module's own script, in the folder it was unpacked into.
pub type Script<'a> = &'a mut dyn FnMut(&Running<'_>, &AtomicBool) -> Result<()>;

/// A module put into the store, as the page tells it went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Added {
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    /// A module of that id was served before, and its folder is taken now.
    pub replaced: bool,
}

/// What a module installs by: the script it brings, or the script of old
/// that unpacks what it needs itself.
enum Shape {
    /// A `customize.sh`, which unpacks the zip itself where it says
    /// `SKIPUNZIP=1`.
    Customize { skip_unzip: bool },
    /// An `install.sh`, of the modules made before `customize.sh` was.
    Legacy,
}

impl Shape {
    fn legacy(&self) -> bool {
        matches!(self, Shape::Legacy)
    }

    /// Whether the module puts nothing in place without its script.
    fn needs_script(&self) -> bool {
        match self {
            Shape::Customize { skip_unzip } => *skip_unzip,
            Shape::Legacy => true,
        }
    }
}

/// Unpack the module the zip at `zip` holds into the store under the
/// `/data/adb` at `adb`, in place of a module of the same id.
///
/// `script` runs the script the module brings, once what the zip holds is
/// unpacked and given its bits and its label, and before it is put in place:
/// what the script leaves in the folder is what the system gets. A module
/// whose script fails, or that is stopped, goes nowhere.
pub fn add(
    adb: &Path,
    zip: &Path,
    installed: Option<&Installed>,
    cancel: &AtomicBool,
    tell: &mut dyn FnMut(Told),
    script: Option<Script<'_>>,
) -> Result<Added> {
    let file = File::open(zip).with_context(|| format!("open {}", zip.display()))?;
    let mut archive = ZipArchive::new(file).with_context(|| format!("read {}", zip.display()))?;
    let Described { id, name, version, author } = describe(&mut archive, zip)?;
    let shape = shape(&mut archive, zip)?;
    ensure!(
        script.is_some() || !shape.needs_script(),
        "{id} puts nothing in place without the script it brings"
    );
    let take = |entry: &str| -> Option<PathBuf> { take(&shape, entry) };
    let total = files(&mut archive, &take);
    // The store and the staging area beside it carry the label of the
    // system's own files, as a solution makes them.
    let modules = adb.join("modules");
    let staging_root = adb.join("modules_update");
    fs::create_dir_all(&modules).with_context(|| format!("make {}", modules.display()))?;
    fs::create_dir_all(&staging_root).with_context(|| format!("make {}", staging_root.display()))?;
    perm::set_label(&modules, perm::SYSTEM)?;
    perm::set_label(&staging_root, perm::SYSTEM)?;
    let staging = staging_root.join(&id);
    if staging.exists() {
        fs::remove_dir_all(&staging).with_context(|| format!("clear {}", staging.display()))?;
    }
    fs::create_dir_all(&staging).with_context(|| format!("make {}", staging.display()))?;
    // The folder is labelled before anything goes in it, as both Magisk's
    // installer and KernelSU's label the folder they make.
    perm::set_label(&staging, perm::SYSTEM)?;
    // What the script works in, which is no part of the module.
    let tmp = PathBuf::from(format!("/tmp/skyward-{id}"));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).with_context(|| format!("make {}", tmp.display()))?;
    perm::set_label(&tmp, perm::SYSTEM)?;
    let unpacked = unpack(&mut archive, &shape, &staging, &tmp, cancel, tell, total)
        .and_then(|()| match shape {
            // What the module's own script unpacks is its to give its bits
            // to, as the solutions leave it.
            Shape::Customize { skip_unzip: false } => perms(&staging),
            _ => Ok(()),
        })
        .and_then(|()| match script {
            Some(run) => {
                let at = Running {
                    dir: &staging,
                    id: &id,
                    name: &name,
                    author: author.as_deref(),
                    zip,
                    tmp: &tmp,
                    legacy: shape.legacy(),
                    installed,
                };
                run(&at, cancel).with_context(|| format!("install {id}"))
            }
            None => Ok(()),
        });
    if let Err(e) = unpacked {
        // Nothing of a module that did not go in whole is left behind, and
        // the module it was to replace is served as it was.
        let _ = fs::remove_dir_all(&staging);
        let _ = fs::remove_dir_all(&tmp);
        return Err(e);
    }
    // Whatever the script did with the folder it worked in, the install
    // leaves nothing of its own behind.
    let _ = fs::remove_dir_all(&tmp);
    let replaced = crate::store::holds(adb, &id);
    place(adb, &staging, &id)?;
    Ok(Added { id, name, version, replaced })
}

/// What of the zip goes in, and where: a module's own files, without the
/// signature folder a zip carries, the script alone where it unpacks the
/// rest itself, and a module of old's few files unpacked flat where its
/// script looks for them.
fn take(shape: &Shape, entry: &str) -> Option<PathBuf> {
    match shape {
        Shape::Customize { skip_unzip: false } => {
            if entry.starts_with("META-INF/") {
                None
            } else {
                Some(PathBuf::from(entry))
            }
        }
        Shape::Customize { skip_unzip: true } => match entry {
            PROP | SCRIPT => Some(PathBuf::from(entry)),
            _ => None,
        },
        Shape::Legacy => {
            let flat = |name: &str| Some(PathBuf::from(name));
            match entry {
                PROP | LEGACY | "uninstall.sh" => flat(entry),
                _ => match entry.strip_prefix("common/") {
                    Some(rest) if !rest.is_empty() => flat(rest),
                    _ => None,
                },
            }
        }
    }
}

/// What a module's own prop says it is.
struct Described {
    id: String,
    name: String,
    version: Option<String>,
    author: Option<String>,
}

/// What a module's own prop says it is, read from the zip before anything of
/// it is unpacked: the id names the folder it goes in, so it is read first,
/// and a zip that holds no prop, or one whose id is no name, is no module.
fn describe(archive: &mut ZipArchive<File>, zip: &Path) -> Result<Described> {
    let mut text = String::new();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).with_context(|| format!("read {}", zip.display()))?;
        if entry.name() == PROP {
            entry.read_to_string(&mut text).with_context(|| format!("read {PROP} in {}", zip.display()))?;
            break;
        }
    }
    ensure!(!text.is_empty(), "{} holds no {PROP}", zip.display());
    let fields = module::fields(&text);
    let field = |key: &str| fields.get(key).map(|v| v.as_str()).filter(|v| !v.is_empty());
    let Some(id) = field("id") else { bail!("{PROP} names no id") };
    ensure!(module::valid_id(id), "{id:?} is no module's name");
    Ok(Described {
        id: id.to_string(),
        name: field("name").unwrap_or(id).to_string(),
        version: field("version").map(str::to_string),
        author: field("author").map(str::to_string),
    })
}

/// What the zip installs by, read from the scripts it holds.
fn shape(archive: &mut ZipArchive<File>, zip: &Path) -> Result<Shape> {
    let (mut script, mut legacy) = (false, false);
    for i in 0..archive.len() {
        let entry = archive.by_index(i).with_context(|| format!("read {}", zip.display()))?;
        match entry.name() {
            SCRIPT => script = true,
            LEGACY => legacy = true,
            _ => {}
        }
    }
    if script {
        let mut text = String::new();
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).with_context(|| format!("read {}", zip.display()))?;
            if entry.name() == SCRIPT {
                entry.read_to_string(&mut text).with_context(|| format!("read {SCRIPT} in {}", zip.display()))?;
                break;
            }
        }
        // A script that unpacks the zip itself says so, and what is unpacked
        // is its to give its bits and its label to.
        let skip_unzip = text.lines().any(|line| line.trim() == "SKIPUNZIP=1");
        return Ok(Shape::Customize { skip_unzip });
    }
    ensure!(legacy, "{} holds neither {SCRIPT} nor {LEGACY}", zip.display());
    Ok(Shape::Legacy)
}

/// How many files the zip puts in, folders not among them.
fn files(archive: &mut ZipArchive<File>, take: &dyn Fn(&str) -> Option<PathBuf>) -> u64 {
    (0..archive.len())
        .filter(|&i| archive.by_index(i).is_ok_and(|entry| !entry.is_dir() && take(entry.name()).is_some()))
        .count() as u64
}

/// Unpack what the zip holds, and what the shape says of it goes in, a file
/// at a time, until `cancel` says to stop.
fn unpack(
    archive: &mut ZipArchive<File>,
    shape: &Shape,
    staging: &Path,
    tmp: &Path,
    cancel: &AtomicBool,
    tell: &mut dyn FnMut(Told),
    total: u64,
) -> Result<()> {
    let mut done = 0;
    for i in 0..archive.len() {
        if cancel.load(Ordering::Relaxed) {
            return Err(Stopped.into());
        }
        let mut entry = archive.by_index(i).context("read the zip")?;
        // A name that would reach out of the folder is no name a zip of a
        // module may carry.
        let Some(rel) = entry.enclosed_name() else {
            bail!("{} reaches out of the module", entry.name());
        };
        let Some(at) = take(shape, &entry.name().replace('\\', "/")) else { continue };
        let base = if shape.legacy() { tmp } else { staging };
        let path = base.join(&at);
        if entry.is_dir() {
            fs::create_dir_all(&path).with_context(|| format!("make {}", path.display()))?;
            continue;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| format!("make {}", parent.display()))?;
        }
        // A link the zip holds keeps what it points at as its content.
        if entry.unix_mode().is_some_and(|mode| mode & 0o170000 == 0o120000) {
            let mut target = String::new();
            entry.read_to_string(&mut target).with_context(|| format!("read the link {}", rel.display()))?;
            let _ = fs::remove_file(&path);
            std::os::unix::fs::symlink(target.trim_end_matches('\0'), &path)
                .with_context(|| format!("link {} to {target}", path.display()))?;
            done += 1;
            tell(Told::Unpacked { done, total });
            continue;
        }
        let mut written = File::create(&path).with_context(|| format!("make {}", path.display()))?;
        io::copy(&mut entry, &mut written).with_context(|| format!("write {}", path.display()))?;
        drop(written);
        // What the zip says of the file's bits, for the scripts that unpack
        // nothing themselves; the installers give every file its own after.
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(&path, fs::Permissions::from_mode(mode & 0o777))
                .with_context(|| format!("set the bits of {}", path.display()))?;
        }
        done += 1;
        tell(Told::Unpacked { done, total });
    }
    Ok(())
}

/// What the installers give the files of a module they unpacked: the bits,
/// the owner and the label of the system's own, then those of the folders the
/// system runs programs from, and of what it mounts over vendor.
fn perms(dir: &Path) -> Result<()> {
    perm::tree(dir, 0o755, 0o644, (0, 0), perm::SYSTEM)?;
    for at in ["system/bin", "system/xbin", "system/system_ext/bin"] {
        let folder = dir.join(at);
        if folder.is_dir() {
            perm::tree(&folder, 0o755, 0o755, (0, 2000), perm::SYSTEM)?;
        }
    }
    // KernelSU labels all of what a module mounts over vendor; Magisk's
    // installer labels its `bin` alone, which this covers.
    let vendor = dir.join("system/vendor");
    if vendor.is_dir() {
        perm::tree(&vendor, 0o755, 0o755, (0, 2000), perm::VENDOR)?;
    }
    Ok(())
}

/// Put what was unpacked in `staging` in place of the module `id`, whose
/// folder goes whole if there is one.
fn place(adb: &Path, staging: &Path, id: &str) -> Result<()> {
    let modules = adb.join("modules");
    let dest = modules.join(id);
    if dest.exists() {
        fs::remove_dir_all(&dest).with_context(|| format!("clear {}", dest.display()))?;
    }
    fs::rename(staging, &dest).with_context(|| format!("put {} in place", dest.display()))?;
    // A script that unpacked its own files may have left the folder itself
    // as it was.
    perm::set_label(&dest, perm::SYSTEM)?;
    Ok(())
}

/// Where a module being installed is unpacked: the staging area of
/// `/data/adb` at `adb`, in a folder of the module's id.
pub fn staging(adb: &Path, id: &str) -> PathBuf {
    adb.join("modules_update").join(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt as _;
    use zip::write::SimpleFileOptions;

    /// A module in a zip, as one comes: its prop, a script, a file under a
    /// folder, and a folder of its own.
    fn module_zip(dir: &Path, prop: &str) -> PathBuf {
        let path = dir.join("module.zip");
        let mut w = zip::ZipWriter::new(File::create(&path).unwrap());
        let plain = SimpleFileOptions::default();
        let executable = plain.unix_permissions(0o755);
        w.add_directory("system/bin", plain).unwrap();
        w.start_file(PROP, plain).unwrap();
        w.write_all(prop.as_bytes()).unwrap();
        w.start_file(SCRIPT, executable).unwrap();
        w.write_all(b"#!/sbin/sh\n").unwrap();
        w.start_file("system/bin/tool", plain).unwrap();
        w.write_all(b"tool").unwrap();
        w.start_file("META-INF/com/google/android/update-binary", plain).unwrap();
        w.write_all(b"#!/sbin/sh\n").unwrap();
        w.finish().unwrap();
        path
    }

    fn phone() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("adb/modules")).unwrap();
        dir
    }

    /// One install at a time, as the screen allows: the folder a script works
    /// in is named after the module, and two installs of one module would
    /// take each other's.
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn install(adb: &Path, zip: &Path) -> Result<Added> {
        add(adb, zip, None, &AtomicBool::new(false), &mut |_| {}, None)
    }

    #[test]
    fn a_module_is_unpacked_into_the_folder_its_id_names_and_put_in_place() {
        let phone = phone();
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let adb = phone.path().join("adb");
        let dir = tempfile::tempdir().unwrap();
        let zip = module_zip(dir.path(), "id=zram\nname=Zram\nversion=1.2\n");
        let mut told = Vec::new();
        let added =
            add(&adb, &zip, None, &AtomicBool::new(false), &mut |t| told.push(t), None).unwrap();
        assert_eq!(added, Added { id: "zram".into(), name: "Zram".into(), version: Some("1.2".into()), replaced: false });
        let module = adb.join("modules/zram");
        assert_eq!(fs::read_to_string(module.join(PROP)).unwrap(), "id=zram\nname=Zram\nversion=1.2\n");
        assert_eq!(fs::read(module.join("system/bin/tool")).unwrap(), b"tool");
        assert!(!module.join("META-INF").exists(), "the signature folder is no part of the module");
        assert!(!adb.join("modules_update/zram").exists(), "the staging folder goes once the module is in place");
        assert_eq!(told.last(), Some(&Told::Unpacked { done: 3, total: 3 }), "three files, the signature folder not among them");
    }

    #[test]
    fn the_files_are_given_the_bits_the_installers_give_them() {
        let phone = phone();
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let adb = phone.path().join("adb");
        let dir = tempfile::tempdir().unwrap();
        let zip = module_zip(dir.path(), "id=zram\nname=Zram\n");
        install(&adb, &zip).unwrap();
        let module = adb.join("modules/zram");
        let bits = |at: &str| fs::metadata(module.join(at)).unwrap().permissions().mode() & 0o777;
        assert_eq!(bits(PROP), 0o644, "a file of the module is readable");
        assert_eq!(bits("system/bin"), 0o755, "a folder it mounts is walked into");
        assert_eq!(bits("system/bin/tool"), 0o755, "a program it mounts is run");
    }

    #[test]
    fn a_module_of_the_same_id_is_replaced_whole() {
        let phone = phone();
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let adb = phone.path().join("adb");
        let old = adb.join("modules/zram");
        fs::create_dir_all(old.join("system/bin")).unwrap();
        fs::write(old.join(PROP), "id=zram\nname=Zram\n").unwrap();
        fs::write(old.join("system/bin/left-over"), b"gone").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let zip = module_zip(dir.path(), "id=zram\nname=Zram\nversion=2\n");
        let added = install(&adb, &zip).unwrap();
        assert!(added.replaced);
        assert!(!old.join("system/bin/left-over").exists(), "nothing of the module it replaces is left");
        assert_eq!(fs::read_to_string(old.join(PROP)).unwrap(), "id=zram\nname=Zram\nversion=2\n");
    }

    #[test]
    fn a_zip_that_is_no_module_is_refused_and_leaves_nothing() {
        let phone = phone();
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let adb = phone.path().join("adb");
        let dir = tempfile::tempdir().unwrap();
        for (prop, why) in [("name=No id\n", "no id"), ("id=1bad\nname=Bad\n", "no name"), ("", "no prop")] {
            let zip = dir.path().join("module.zip");
            let mut w = zip::ZipWriter::new(File::create(&zip).unwrap());
            if !prop.is_empty() {
                w.start_file(PROP, SimpleFileOptions::default()).unwrap();
                w.write_all(prop.as_bytes()).unwrap();
            }
            w.start_file("readme.txt", SimpleFileOptions::default()).unwrap();
            w.write_all(b"nothing").unwrap();
            w.finish().unwrap();
            assert!(install(&adb, &zip).is_err(), "{why}");
            assert!(!adb.join("modules_update").exists() || fs::read_dir(adb.join("modules_update")).unwrap().next().is_none(), "{why}");
        }
    }

    #[test]
    fn a_name_that_reaches_out_of_the_module_is_no_name_a_zip_may_carry() {
        let phone = phone();
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let adb = phone.path().join("adb");
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("module.zip");
        let mut w = zip::ZipWriter::new(File::create(&zip).unwrap());
        w.start_file(PROP, SimpleFileOptions::default()).unwrap();
        w.write_all(b"id=zram\nname=Zram\n").unwrap();
        w.start_file(SCRIPT, SimpleFileOptions::default()).unwrap();
        w.write_all(b"#!/sbin/sh\n").unwrap();
        w.start_file("../outside", SimpleFileOptions::default()).unwrap();
        w.write_all(b"out").unwrap();
        w.finish().unwrap();
        assert!(install(&adb, &zip).is_err());
        assert!(!dir.path().join("outside").exists());
        assert!(!adb.join("modules/zram").exists());
    }

    #[test]
    fn an_install_stopped_at_the_folders_taken_so_far_leaves_none_of_it() {
        let phone = phone();
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let adb = phone.path().join("adb");
        let dir = tempfile::tempdir().unwrap();
        let zip = module_zip(dir.path(), "id=zram\nname=Zram\n");
        let cancel = AtomicBool::new(true);
        let stopped = add(&adb, &zip, None, &cancel, &mut |_| {}, None);
        assert!(stopped.is_err_and(|e| e.is::<Stopped>()));
        assert!(!adb.join("modules/zram").exists());
        assert!(!staging(&adb, "zram").exists(), "the staging folder goes too");
    }

    #[test]
    fn the_script_of_a_module_runs_in_it_before_it_is_put_in_place_and_what_it_leaves_is_served() {
        let phone = phone();
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let adb = phone.path().join("adb");
        let dir = tempfile::tempdir().unwrap();
        let zip = module_zip(dir.path(), "id=zram\nname=Zram\n");
        let mut ran_in = None;
        let mut written = |at: &Running<'_>, _cancel: &AtomicBool| {
            ran_in = Some((at.dir.to_path_buf(), at.tmp.to_path_buf(), at.legacy));
            fs::write(at.dir.join("made-by-script"), b"yes").unwrap();
            Ok(())
        };
        add(&adb, &zip, None, &AtomicBool::new(false), &mut |_| {}, Some(&mut written)).unwrap();
        let (where_, tmp, legacy) = ran_in.expect("the script ran");
        assert_eq!(where_, adb.join("modules_update/zram"), "unpacked there first, and then the script runs in it");
        assert!(tmp.ends_with("skyward-zram") && !tmp.exists(), "the folder it worked in goes once it has");
        assert!(!legacy);
        assert_eq!(fs::read(adb.join("modules/zram/made-by-script")).unwrap(), b"yes");
        assert_eq!(fs::read(adb.join("modules/zram/system/bin/tool")).unwrap(), b"tool", "what the zip holds is there beside it");
    }

    #[test]
    fn a_module_whose_script_fails_is_put_nowhere() {
        let phone = phone();
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let adb = phone.path().join("adb");
        let dir = tempfile::tempdir().unwrap();
        let zip = module_zip(dir.path(), "id=zram\nname=Zram\n");
        let mut failed = |_: &Running<'_>, _: &AtomicBool| Err(anyhow::anyhow!("customize.sh ended as it started: exit status: 1"));
        assert!(add(&adb, &zip, None, &AtomicBool::new(false), &mut |_| {}, Some(&mut failed)).is_err());
        assert!(!adb.join("modules/zram").exists(), "nothing of it is served");
        assert!(!staging(&adb, "zram").exists(), "and nothing of it is left behind either");
    }

    #[test]
    fn a_module_that_unpacks_its_own_files_is_not_unpacked_for_it_and_is_refused_without_its_script() {
        let phone = phone();
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let adb = phone.path().join("adb");
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("module.zip");
        let mut w = zip::ZipWriter::new(File::create(&zip).unwrap());
        w.start_file(PROP, SimpleFileOptions::default()).unwrap();
        w.write_all(b"id=zram\nname=Zram\n").unwrap();
        w.start_file(SCRIPT, SimpleFileOptions::default()).unwrap();
        w.write_all(b"SKIPUNZIP=1\n").unwrap();
        w.start_file("system/bin/tool", SimpleFileOptions::default()).unwrap();
        w.write_all(b"tool").unwrap();
        w.finish().unwrap();
        assert!(install(&adb, &zip).is_err(), "its script is the only way in");
        let mut ran = false;
        let mut script = |at: &Running<'_>, _: &AtomicBool| {
            ran = true;
            assert!(!at.dir.join("system/bin/tool").exists(), "the module unpacks that itself");
            assert!(at.dir.join(SCRIPT).is_file(), "but it is given its script");
            Ok(())
        };
        add(&adb, &zip, None, &AtomicBool::new(false), &mut |_| {}, Some(&mut script)).unwrap();
        assert!(ran);
    }

    #[test]
    fn a_module_of_old_is_unpacked_flat_for_its_script_to_take() {
        let phone = phone();
        let _turn = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
        let adb = phone.path().join("adb");
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("module.zip");
        let mut w = zip::ZipWriter::new(File::create(&zip).unwrap());
        for (name, data) in [
            (PROP, &b"id=zram\nname=Zram\n"[..]),
            (LEGACY, &b"print_modname() { :; }\non_install() { :; }\nset_permissions() { :; }\n"[..]),
            ("common/util.sh", &b"# a file the script reads\n"[..]),
        ] {
            w.start_file(name, SimpleFileOptions::default()).unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap();
        let mut seen = None;
        let mut script = |at: &Running<'_>, _: &AtomicBool| {
            seen = Some((at.legacy, at.tmp.join(LEGACY).is_file(), at.tmp.join("util.sh").is_file()));
            fs::write(at.dir.join(PROP), b"id=zram\nname=Zram\n").unwrap();
            Ok(())
        };
        add(&adb, &zip, None, &AtomicBool::new(false), &mut |_| {}, Some(&mut script)).unwrap();
        assert_eq!(seen, Some((true, true, true)), "the script and what it shares are in the folder it works in, flat");
        assert!(adb.join("modules/zram").is_dir());
    }
}
