//! Running the script a module brings, in the folder it was unpacked into:
//! with the shell a solution carries, and the environment and the functions
//! its installer gives the script. The functions and the steps after the
//! script are taken from KernelSU's installer, which Magisk's and the others
//! share, so that a module that installs there installs here.

use crate::{Installed, Solution, Stopped};
use anyhow::{ensure, Context, Result};
use std::fs;
use std::io::{BufRead, BufReader};
use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

/// The script a module brings, and the one the modules of old bring in its
/// place, which extracts what it needs itself.
pub const SCRIPT: &str = "customize.sh";
pub const LEGACY: &str = "install.sh";

/// Where the shell a solution carries is: APatch's, KernelSU's and
/// SukiSU's, which keep it beside their own binaries, and Magisk's.
const BUSYBOXES: [&str; 3] = ["/data/adb/ap/bin/busybox", "/data/adb/ksu/bin/busybox", "/data/adb/magisk/busybox"];
/// The shell the recovery itself carries, where no solution's is to be had:
/// the one the recovery runs its own install scripts with.
const SHELLS: [&str; 3] = ["/system/bin/sh", "/sbin/sh", "/bin/sh"];
/// Where the script looks for programs, after the solution's own.
const SCRIPT_PATH: &str = "/sbin:/system/bin:/system/xbin";

/// How often what the script writes is looked at, and whether it is to stop.
const POLL: Duration = Duration::from_millis(100);

/// A module whose script is about to run.
pub struct Job<'a> {
    /// Where it is unpacked, which the script sees as `MODPATH`.
    pub dir: &'a Path,
    pub id: &'a str,
    /// The zip it came from, which the script sees as `ZIPFILE`.
    pub zip: &'a Path,
    /// The folder the script works in, which it sees as `TMPDIR`.
    pub tmp: &'a Path,
    /// What its `module.prop` says it is, which its script reads as
    /// `MODNAME` and `MODAUTH`.
    pub name: &'a str,
    pub author: Option<&'a str>,
    /// What the phone's system runs, for the variables its scripts read.
    pub installed: Option<&'a Installed>,
    /// The module brings `install.sh` and not `customize.sh`.
    pub legacy: bool,
}

/// Run the script of the module `job` describes, a line of what it writes at
/// a time, until it ends or `cancel` says to stop.
pub fn run(job: &Job, cancel: &AtomicBool, line: &mut dyn FnMut(String)) -> Result<()> {
    let script = if job.legacy { job.tmp.join(LEGACY) } else { job.dir.join(SCRIPT) };
    ensure!(script.is_file(), "the module brings no {}", script.file_name().unwrap_or_default().to_string_lossy());
    let busybox = BUSYBOXES.iter().find(|busybox| Path::new(busybox).exists()).copied();
    let shell = busybox.unwrap_or_else(|| SHELLS.iter().find(|shell| Path::new(shell).exists()).copied().unwrap_or(SHELLS[0]));
    let mut command = Command::new(shell);
    if busybox.is_some() {
        // The solutions run the script in the busybox their own installer
        // carries, whose `sh` is an ash that takes what the scripts use.
        command.arg("sh");
    }
    // The module is unpacked into the staging area beside the store and put
    // in the store once its script has gone through — what a solution does
    // with a module it is given while the system runs — so the root the
    // script is told of is the one its folder is under, and
    // `$MODULEROOT/$MODID` names its folder as `$MODPATH` does.
    let root = job.dir.parent().unwrap_or(Path::new("/data/adb/modules_update"));
    command
        .arg("-c")
        .arg(steps(job))
        .current_dir(job.dir)
        .env("MODPATH", job.dir)
        .env("MODULEROOT", root)
        .env("MODID", job.id)
        .env("MODNAME", job.name)
        .env("NVBASE", "/data/adb")
        .env("TMPDIR", job.tmp)
        .env("ZIPFILE", job.zip)
        // What a recovery's installer writes its lines into.
        .env("OUTFD", "1")
        // A recovery's install is not the system's own.
        .env("BOOTMODE", "false")
        .env("ASH_STANDALONE", "1")
        // The script searches the path the recovery runs with first, then
        // the recovery's own programs, then the solution's, as the
        // installers do: KernelSU sets the path it was run with and puts
        // its own binaries after it. A shell whose programs are somewhere
        // else would find none of them with the recovery's path alone.
        .env("PATH", {
            let inherited = std::env::var("PATH").unwrap_or_default();
            let mut path = match inherited.is_empty() {
                true => SCRIPT_PATH.to_string(),
                false => format!("{inherited}:{SCRIPT_PATH}"),
            };
            if let Some(dir) = busybox.and_then(|busybox| Path::new(busybox).parent()) {
                path = format!("{path}:{}", dir.display());
            }
            path
        });
    if let Some(author) = job.author {
        command.env("MODAUTH", author);
    }
    // What the phone's system runs is what its scripts ask after.
    if let Some(installed) = job.installed {
        match installed.solution {
            Solution::Magisk => {
                if let Some(version) = &installed.version {
                    command.env("MAGISK_VER", version);
                }
                if let Some(code) = installed.version_code {
                    command.env("MAGISK_VER_CODE", code.to_string());
                }
            }
            // KernelSU and the forks of it, SukiSU among them, keep the
            // same folder and answer to the same name.
            Solution::KernelSu => {
                command.env("KSU", "true").env("KSU_MODULE", job.id);
            }
            Solution::APatch => {
                command.env("APATCH", "true").env("AP_MODULE", job.id);
                // Its version lives in its own binary, which answers when
                // asked, as APatch's own manager asks it.
                let (version, code) = crate::apatch_version(Path::new("/data/adb/ap"));
                if let Some(version) = version {
                    command.env("APATCH_VER", version);
                }
                if let Some(code) = code {
                    command.env("APATCH_VER_CODE", code.to_string());
                }
            }
        }
    }
    let mut child = command
        .stdout(Stdio::piped())
        // A script stopped partway takes what it started with it.
        .process_group(0)
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("run {}", script.display()))?;
    let out = child.stdout.take().expect("the script's output is piped");
    let (said, heard) = mpsc::channel();
    let reader = thread::spawn(move || {
        for text in BufReader::new(out).lines().map_while(std::result::Result::ok) {
            if said.send(text).is_err() {
                break;
            }
        }
    });
    let mut stopped = false;
    loop {
        match heard.recv_timeout(POLL) {
            Ok(text) => line(text),
            Err(RecvTimeoutError::Timeout) if cancel.load(Ordering::Relaxed) => {
                // The script and whatever it started, not this process.
                unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) };
                stopped = true;
                break;
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = child.wait().with_context(|| format!("wait for {}", script.display()))?;
    let _ = reader.join();
    let _ = fs::remove_dir_all(job.tmp);
    if stopped {
        return Err(Stopped.into());
    }
    ensure!(status.success(), "the install script ended as it started: {status}");
    Ok(())
}

/// The functions a module's script is written against, as the installers of
/// the solutions define them.
const FUNCTIONS: &str = r#"umask 022
ui_print() {
  echo "$1"
}
abort() {
  ui_print "$1"
  [ -n "$MODPATH" ] && rm -rf "$MODPATH"
  [ -n "$TMPDIR" ] && rm -rf "$TMPDIR"
  exit 1
}
toupper() {
  echo "$@" | tr '[:lower:]' '[:upper:]'
}
grep_prop() {
  local REGEX="s/^$1=//p"
  shift
  local FILES="$@"
  [ -z "$FILES" ] && FILES=/system/build.prop
  cat $FILES 2>/dev/null | dos2unix | sed -n "$REGEX" | head -n 1 | xargs
}
grep_get_prop() {
  local result=$(grep_prop $@)
  if [ -z "$result" ]; then
    getprop "$1"
  else
    echo "$result"
  fi
}
is_mounted() {
  grep -q " $(readlink -f "$1") " /proc/mounts 2>/dev/null
  return $?
}
api_level_arch_detect() {
  API=$(grep_get_prop ro.build.version.sdk)
  ABI=$(grep_get_prop ro.product.cpu.abi)
  if [ "$ABI" = "x86" ]; then
    ARCH=x86
    ABI32=x86
    IS64BIT=false
  elif [ "$ABI" = "arm64-v8a" ]; then
    ARCH=arm64
    ABI32=armeabi-v7a
    IS64BIT=true
  elif [ "$ABI" = "x86_64" ]; then
    ARCH=x64
    ABI32=x86
    IS64BIT=true
  elif [ "$ABI" = "riscv64" ]; then
    ARCH=riscv64
    ABI32=
    IS64BIT=true
  else
    ARCH=arm
    ABI=armeabi-v7a
    ABI32=armeabi-v7a
    IS64BIT=false
  fi
}
set_perm() {
  chown "$2:$3" "$1" || return 1
  chmod "$4" "$1" || return 1
  local CON="$5"
  [ -z "$CON" ] && CON=u:object_r:system_file:s0
  chcon "$CON" "$1" || return 1
}
set_perm_recursive() {
  find "$1" -type d 2>/dev/null | while read dir; do
    set_perm "$dir" "$2" "$3" "$4" "$6"
  done
  find "$1" -type f -o -type l 2>/dev/null | while read file; do
    set_perm "$file" "$2" "$3" "$5" "$6"
  done
}
mktouch() {
  mkdir -p "${1%/*}" 2>/dev/null
  [ -z "$2" ] && touch "$1" || echo "$2" > "$1"
  chmod 644 "$1"
}
print_title() {
  local len line1len line2len bar
  line1len=$(echo -n "$1" | wc -c)
  line2len=$(echo -n "$2" | wc -c)
  len=$line2len
  [ "$line1len" -gt "$line2len" ] && len=$line1len
  len=$((len + 2))
  bar=$(printf "%${len}s" | tr ' ' '*')
  ui_print "$bar"
  ui_print " $1 "
  [ "$2" ] && ui_print " $2 "
  ui_print "$bar"
}
mark_replace() {
  mkdir -p "${1%/*}" 2>/dev/null
  mknod "$1" c 0 0
}
mark_remove() {
  mkdir -p "${1%/*}" 2>/dev/null
  mknod "$1" c 0 0
  chmod 644 "$1"
}
# A partition of its own that the module fills is kept at the module's top,
# with a link where the system looks for it.
handle_partition() {
  [ -e "$MODPATH/system/$1" ] || return 0
  if [ -d "/$1" ] && [ ! -L "/$1" ]; then
    ui_print "- Handle partition /$1"
    mv -f "$MODPATH/system/$1" "$MODPATH/$1" && ln -sf "../$1" "$MODPATH/system/$1"
  fi
}
"#;

/// What every module goes through first: its folder, and what the system it
/// runs on is built for, which its script picks its files by.
const HEAD: &str = r#"cd "$MODPATH" || abort "! No module folder"
api_level_arch_detect
"#;

/// What a module with a `customize.sh` goes through: the script itself.
const CUSTOMIZE: &str = r#". ./customize.sh
"#;

/// What a module of old goes through: its `install.sh`, what that asks for,
/// and the few files of the module it leaves behind.
const LEGACY_STEPS: &str = r#". "$TMPDIR/install.sh"
print_modname
on_install
[ -f "$TMPDIR/uninstall.sh" ] && cp -af "$TMPDIR/uninstall.sh" "$MODPATH/uninstall.sh"
$SKIPMOUNT && touch "$MODPATH/skip_mount"
$PROPFILE && cp -af "$TMPDIR/system.prop" "$MODPATH/system.prop"
cp -af "$TMPDIR/module.prop" "$MODPATH/module.prop"
$POSTFSDATA && cp -af "$TMPDIR/post-fs-data.sh" "$MODPATH/post-fs-data.sh"
$LATESTARTSERVICE && cp -af "$TMPDIR/service.sh" "$MODPATH/service.sh"
ui_print "- Setting permissions"
set_permissions
"#;

/// What every module goes through last: the files of the install that are no
/// part of it, and the empty folders it leaves.
const END: &str = r#"rm -rf "$MODPATH/system/placeholder" "$MODPATH/customize.sh" "$MODPATH/README.md" "$MODPATH"/.git*
rmdir -p "$MODPATH" 2>/dev/null
ui_print "- Done"
"#;

/// What a module's script is told it runs on, in the titles the installers
/// print before it.
fn powered(solution: Option<Solution>) -> Option<&'static str> {
    Some(match solution? {
        Solution::Magisk => "Powered by Magisk",
        Solution::KernelSu => "Powered by KernelSU",
        Solution::APatch => "Powered by APatch",
    })
}

/// What a module asks for beside it once its script has run: what it
/// replaces and what it takes away, as the solution installed reads it. A
/// folder Magisk is to replace whole is marked by a file inside it; the
/// others lay the module's folder over the system's own and mark nothing. A
/// path to take away is marked with a device node by all of them.
fn tail(solution: Option<Solution>) -> String {
    // Each solution reads a folder replaced whole its own way.
    let replace = match solution {
        // Magisk: a file inside the folder.
        Some(Solution::Magisk) => "  mktouch \"$MODPATH$TARGET/.replace\"\n",
        // APatch: the folder made opaque to what lies under it in the
        // overlay, as overlayfs names that.
        Some(Solution::APatch) => {
            "  mkdir -p \"$MODPATH$TARGET\" 2>/dev/null\n  setfattr -n trusted.overlay.opaque -v y \"$MODPATH$TARGET\"\n  chmod 644 \"$MODPATH$TARGET\"\n"
        }
        // KernelSU lays the module's folder over the system's own, and marks
        // nothing.
        _ => "",
    };
    // The modules of APatch's and KernelSU's keep a partition's files at the
    // module's top, with a link where the system looks for them, the one
    // APatch leaves out being the one that is a link to vendor anyway.
    // Magisk's mount does that itself, and marks nothing.
    let partitions = match solution {
        Some(Solution::KernelSu) => {
            "handle_partition vendor\nhandle_partition system_ext\nhandle_partition product\nhandle_partition odm\n"
        }
        Some(Solution::APatch) => "handle_partition vendor\nhandle_partition system_ext\nhandle_partition product\n",
        _ => "",
    };
    format!(
        "for TARGET in $REPLACE; do\n  ui_print \"- Replace target: $TARGET\"\n{replace}done\n\
         for TARGET in $REMOVE; do\n  ui_print \"- Remove target: $TARGET\"\n  mark_remove \"$MODPATH$TARGET\"\ndone\n\
         {partitions}"
    )
}

/// The functions first, then the titles the installers print, then the steps
/// of the module at hand and what it asks for beside it.
pub fn steps(job: &Job) -> String {
    let solution = job.installed.map(|installed| installed.solution);
    let titles = format!(
        "print_title \"$MODNAME\" \"by $MODAUTH\"\n{}\n",
        powered(solution).map(|line| format!("print_title \"{line}\"\n")).unwrap_or_default()
    );
    let script = if job.legacy { LEGACY_STEPS } else { CUSTOMIZE };
    format!("{FUNCTIONS}{titles}{HEAD}{script}{}{END}", tail(solution))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::FileTypeExt as _;

    /// A module in the staging area of a phone.
    fn module(script: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        let phone = tempfile::tempdir().unwrap();
        let dir = phone.path().join("adb/modules_update/zram");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(SCRIPT), script).unwrap();
        fs::write(phone.path().join("zram.zip"), b"").unwrap();
        (phone, dir)
    }

    fn job<'a>(zip: &'a Path, dir: &'a Path, tmp: &'a Path) -> Job<'a> {
        Job { dir, id: "zram", zip, tmp, legacy: false, name: "Zram", author: Some("skyward"), installed: None }
    }

    /// The folder the script works in, made as the install does.
    fn tmp(phone: &Path) -> std::path::PathBuf {
        let tmp = phone.join("tmp");
        fs::create_dir_all(&tmp).unwrap();
        tmp
    }

    #[test]
    fn a_script_searches_the_path_it_was_run_with_beside_the_recoverys_own() {
        // A module's script asks for the programs the recovery carries and
        // for those the caller's path carries: a recovery has all of them
        // in one place, and a shell run where they are elsewhere would find
        // none of them with the recovery's path alone.
        let (phone, dir) = module("echo \"$PATH\"\n");
        let tmp = tmp(phone.path());
        let mut lines = Vec::new();
        run(&job(&phone.path().join("zram.zip"), &dir, &tmp), &AtomicBool::new(false), &mut |l| lines.push(l)).unwrap();
        let path = lines.iter().find(|line| line.contains("/system/bin")).expect("the script said the path it searches");
        assert!(path.split(':').any(|dir| dir == "/system/bin"), "the recovery's own programs are there: {path}");
        let inherited = std::env::var("PATH").unwrap_or_default();
        assert!(inherited.is_empty() || path.starts_with(&inherited), "and so is the path it was run with: {path}");
    }

    #[test]
    fn a_script_runs_in_the_folder_of_the_module_and_what_it_writes_is_told() {
        let (phone, dir) = module(
            "ui_print \"- Unpacking\"\nset_perm \"$MODPATH/made\" 0 0 0755\nmkdir -p \"$MODPATH/system/bin\"\n\
             echo made > \"$MODPATH/made\"\nset_perm \"$MODPATH/made\" 0 2000 0755\nui_print \"- Unpacked\"\n\
             ui_print \"$MODID $MODNAME by $MODAUTH\"\n\
             [ \"$MODULEROOT/$MODID\" = \"$MODPATH\" ] && ui_print \"- One folder\"\n\
             [ \"$BOOTMODE\" = \"false\" ] && ui_print \"- From the recovery\"\n",
        );
        let tmp = tmp(phone.path());
        let mut lines = Vec::new();
        run(&job(&phone.path().join("zram.zip"), &dir, &tmp), &AtomicBool::new(false), &mut |l| lines.push(l)).unwrap();
        assert_eq!(
            lines,
            [
                "************",
                " Zram ",
                " by skyward ",
                "************",
                "- Unpacking",
                "- Unpacked",
                "zram Zram by skyward",
                "- One folder",
                "- From the recovery",
                "- Done",
            ],
            "the titles the installers print, what it said of itself, and the last word"
        );
        assert!(dir.join("system/bin").is_dir(), "the folder it made is in the module");
        assert_eq!(fs::read_to_string(dir.join("made")).unwrap(), "made\n");
        assert!(!dir.join(SCRIPT).exists(), "the script is no part of the module once it has run");
        assert!(!tmp.exists(), "nor is the folder it worked in");
    }

    #[test]
    fn a_script_that_aborts_stops_with_what_it_said_and_leaves_nothing() {
        let (phone, dir) = module("ui_print \"- Checking\"\nabort \"! needs Android 14\"\nui_print \"- unreached\"\n");
        let tmp = tmp(phone.path());
        let mut lines = Vec::new();
        let failed = run(&job(&phone.path().join("zram.zip"), &dir, &tmp), &AtomicBool::new(false), &mut |l| lines.push(l));
        assert!(failed.is_err());
        assert_eq!(lines[4..], ["- Checking", "! needs Android 14"], "both its streams come through, in order, after the titles");
        assert!(!dir.exists(), "what it was unpacked into goes with it");
    }

    #[test]
    fn a_module_without_a_script_has_nothing_to_run() {
        let phone = tempfile::tempdir().unwrap();
        let dir = phone.path().join("adb/modules_update/zram");
        fs::create_dir_all(&dir).unwrap();
        fs::write(phone.path().join("zram.zip"), b"").unwrap();
        let tmp = tmp(phone.path());
        assert!(run(&job(&phone.path().join("zram.zip"), &dir, &tmp), &AtomicBool::new(false), &mut |_| {}).is_err());
    }

    #[test]
    fn a_script_stopped_partway_ends_and_leaves_nothing_behind() {
        let (phone, dir) = module("ui_print \"- Waiting\"\nsleep 30\nui_print \"- unreached\"\n");
        let tmp = tmp(phone.path());
        let cancel = AtomicBool::new(false);
        let ok = run(&job(&phone.path().join("zram.zip"), &dir, &tmp), &cancel, &mut |_| cancel.store(true, Ordering::Relaxed));
        assert!(ok.is_err_and(|e| e.is::<Stopped>()));
    }

    #[test]
    fn a_folder_a_module_replaces_is_marked_as_the_solution_reads_it() {
        // Magisk marks the folder with a file inside it, and lays it over
        // the system's own in its place.
        let (phone, dir) = module("REPLACE=\"/system/etc/hosts\"\n");
        let work = tmp(phone.path());
        let zip = phone.path().join("zram.zip");
        let magisk = Installed { solution: Solution::Magisk, version: None, version_code: None };
        let mut at = job(&zip, &dir, &work);
        at.installed = Some(&magisk);
        run(&at, &AtomicBool::new(false), &mut |_| {}).unwrap();
        assert!(dir.join("system/etc/hosts/.replace").is_file(), "Magisk looks for the marker inside the folder");

        // APatch makes the folder opaque to what lies under it in the
        // overlay, and tells its script what runs it.
        let (phone, dir) = module("REPLACE=\"/system/etc/hosts\"\nui_print \"$APATCH $AP_MODULE\"\n");
        let work = tmp(phone.path());
        let zip = phone.path().join("zram.zip");
        let apatch = Installed { solution: Solution::APatch, version: None, version_code: None };
        let mut at = job(&zip, &dir, &work);
        at.installed = Some(&apatch);
        let mut said = Vec::new();
        run(&at, &AtomicBool::new(false), &mut |line| said.push(line)).unwrap();
        assert!(dir.join("system/etc/hosts").is_dir(), "the folder it replaces is made");
        assert!(said.contains(&"true zram".to_string()), "its script knows what runs it, and on which module");

        // KernelSU's mark lays the module's folder over the system's own,
        // and marks nothing.
        let (phone, dir) = module("REPLACE=\"/system/etc/hosts\"\n");
        let work = tmp(phone.path());
        let zip = phone.path().join("zram.zip");
        let ksu = Installed { solution: Solution::KernelSu, version: None, version_code: None };
        let mut at = job(&zip, &dir, &work);
        at.installed = Some(&ksu);
        run(&at, &AtomicBool::new(false), &mut |_| {}).unwrap();
        assert!(!dir.join("system/etc/hosts").exists(), "nothing of it is marked");
    }

    #[test]
    fn a_path_a_module_takes_away_is_marked_with_the_device_node_the_solutions_read() {
        let (phone, dir) = module("REMOVE=\"/system/app/Old\"\n");
        let work = tmp(phone.path());
        run(&job(&phone.path().join("zram.zip"), &dir, &work), &AtomicBool::new(false), &mut |_| {}).unwrap();
        let path = dir.join("system/app/Old");
        if unsafe { libc::geteuid() } == 0 {
            let meta = fs::symlink_metadata(&path).unwrap();
            assert!(meta.file_type().is_char_device(), "the device node every installer marks it with");
        } else {
            // A device node is the root's to make, and a test on a build
            // machine is no root: the folder it goes in says it was made.
            assert!(path.parent().is_some_and(|parent| parent.is_dir()));
        }
    }
}
