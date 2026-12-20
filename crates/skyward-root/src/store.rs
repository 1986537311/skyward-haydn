//! The folders under `/data/adb/modules`, each a module, and what the pages
//! tell the solution to do with them.

use crate::module::{self, DISABLE, Module, PROP, REMOVE};
use anyhow::{ensure, Context, Result};
use std::fs::{self, File};
use std::path::{Path, PathBuf};

/// The modules the solution serves, under the `/data/adb` of the data
/// partition at `adb`: a folder with a `module.prop`, the rest left out as
/// the solutions themselves leave it out.
pub fn modules_at(adb: &Path) -> Result<Vec<Module>> {
    let dir = adb.join("modules");
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    for entry in fs::read_dir(&dir).with_context(|| format!("read {}", dir.display()))? {
        let entry = entry.with_context(|| format!("read {}", dir.display()))?;
        let Ok(kind) = entry.file_type() else { continue };
        if !kind.is_dir() {
            continue;
        }
        let Some(id) = entry.file_name().to_str().map(str::to_string) else { continue };
        if !module::valid_id(&id) || !entry.path().join(PROP).is_file() {
            continue;
        }
        // A module whose `module.prop` cannot be read is no module the
        // pages can show, and no module the solution serves either.
        if let Ok(m) = Module::read(&entry.path(), &id) {
            found.push(m);
        }
    }
    found.sort_by_cached_key(|m| (m.name.to_lowercase(), m.id.clone()));
    Ok(found)
}

/// Leave the module out of the next start, or serve it again: the file
/// `disable` beside it says which, as every solution reads it.
pub fn set_enabled(adb: &Path, id: &str, on: bool) -> Result<()> {
    let dir = dir_of(adb, id)?;
    let flag = dir.join(DISABLE);
    match (on, flag.exists()) {
        (false, false) => touch(&flag),
        (true, true) => fs::remove_file(&flag).with_context(|| format!("remove {}", flag.display())),
        _ => Ok(()),
    }
}

/// Have the solution take the module away at the next start, or not: the
/// file `remove` beside it says which.
pub fn set_removing(adb: &Path, id: &str, on: bool) -> Result<()> {
    let dir = dir_of(adb, id)?;
    let flag = dir.join(REMOVE);
    match (on, flag.exists()) {
        (true, false) => touch(&flag),
        (false, true) => fs::remove_file(&flag).with_context(|| format!("remove {}", flag.display())),
        _ => Ok(()),
    }
}

/// Leave every module out of the next start, for a system a module keeps
/// from starting at all; gives how many were served.
pub fn disable_all(adb: &Path) -> Result<usize> {
    let mut count = 0;
    for m in modules_at(adb)? {
        if m.disabled {
            continue;
        }
        set_enabled(adb, &m.id, false)?;
        count += 1;
    }
    Ok(count)
}

/// The folder of the module `id`, which has to be one the store holds.
fn dir_of(adb: &Path, id: &str) -> Result<PathBuf> {
    ensure!(module::valid_id(id), "{id:?} is no module's name");
    let dir = adb.join("modules").join(id);
    ensure!(dir.join(PROP).is_file(), "{id} is not a module the solution serves");
    Ok(dir)
}

fn touch(path: &Path) -> Result<()> {
    File::create(path).with_context(|| format!("write {}", path.display()))?;
    // The solutions read the flag beside the module's files: it carries the
    // label of `/data/adb`, which their daemons read, not the module's own
    // system label, and never the recovery's own domain's. Where the kernel
    // will not take the label, the flag still stands, and the daemon reads
    // it as root.
    let _ = crate::perm::set_label(path, crate::perm::ADB);
    Ok(())
}

/// Whether `id` names a module the store holds, as an install of one has to
/// know before it takes its folder.
pub fn holds(adb: &Path, id: &str) -> bool {
    dir_of(adb, id).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A phone with a solution and the modules named, each with a prop.
    fn phone(ids: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("adb/modules")).unwrap();
        for id in ids {
            let module = dir.path().join("adb/modules").join(id);
            fs::create_dir(&module).unwrap();
            fs::write(module.join(PROP), format!("id={id}\nname={id}\n")).unwrap();
        }
        dir
    }

    #[test]
    fn the_store_is_the_folders_with_a_prop_and_nothing_else() {
        let phone = phone(&["busybox", "zram"]);
        let adb = phone.path().join("adb");
        fs::create_dir(adb.join("modules/not-a-module")).unwrap();
        fs::write(adb.join("modules/a-file"), b"").unwrap();
        fs::create_dir(adb.join("modules/.git")).unwrap();
        fs::write(adb.join("modules/.git/module.prop"), b"id=git\n").unwrap();
        let found = modules_at(&adb).unwrap();
        assert_eq!(found.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["busybox", "zram"], "by name");
        assert!(found.iter().all(|m| m.size > 0), "each takes the room of its prop");
    }

    #[test]
    fn a_store_without_modules_is_an_empty_one() {
        let phone = phone(&[]);
        assert_eq!(modules_at(&phone.path().join("adb")).unwrap(), []);
        fs::remove_dir(phone.path().join("adb/modules")).unwrap();
        assert_eq!(modules_at(&phone.path().join("adb")).unwrap(), [], "no folder, nothing served");
    }

    #[test]
    fn disabling_a_module_leaves_the_file_the_solution_reads_and_enabling_it_takes_the_file_away() {
        let phone = phone(&["zram"]);
        let adb = phone.path().join("adb");
        let flag = adb.join("modules/zram/disable");
        set_enabled(&adb, "zram", false).unwrap();
        assert!(flag.is_file());
        assert!(modules_at(&adb).unwrap()[0].disabled);
        set_enabled(&adb, "zram", false).unwrap();
        assert!(flag.is_file(), "told twice, it stands as told once");
        set_enabled(&adb, "zram", true).unwrap();
        assert!(!flag.exists());
        set_enabled(&adb, "zram", true).unwrap();
        assert!(!flag.exists(), "served twice, it stands as served once");
    }

    #[test]
    fn removing_a_module_is_told_the_same_way_and_put_off_the_same_way() {
        let phone = phone(&["zram"]);
        let adb = phone.path().join("adb");
        let flag = adb.join("modules/zram/remove");
        assert!(!modules_at(&adb).unwrap()[0].removing);
        set_removing(&adb, "zram", true).unwrap();
        assert!(flag.is_file());
        assert!(modules_at(&adb).unwrap()[0].removing);
        set_removing(&adb, "zram", false).unwrap();
        assert!(!flag.exists());
        assert!(!modules_at(&adb).unwrap()[0].removing);
    }

    #[test]
    fn every_module_is_left_out_at_once_and_a_module_left_out_already_is_not_told_again() {
        let phone = phone(&["busybox", "zram", "vim"]);
        let adb = phone.path().join("adb");
        set_enabled(&adb, "vim", false).unwrap();
        assert_eq!(disable_all(&adb).unwrap(), 2, "the one already left out is not among them");
        let all = modules_at(&adb).unwrap();
        assert!(all.iter().all(|m| m.disabled));
    }

    #[test]
    fn only_a_module_the_store_holds_is_worked_on_and_no_name_reaches_out_of_it() {
        let phone = phone(&["zram"]);
        let adb = phone.path().join("adb");
        for bad in ["", "nope", "../zram", "zram/../zram", ".hidden"] {
            assert!(set_enabled(&adb, bad, false).is_err(), "{bad:?} is no module there");
        }
        assert!(!holds(&adb, "nope"));
        assert!(holds(&adb, "zram"));
        assert!(!adb.join("modules/zram/disable").exists(), "nothing was written for a name that is none");
    }
}
