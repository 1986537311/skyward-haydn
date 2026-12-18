//! Installed Android applications as the data partition keeps them: what is
//! installed, what its manifest calls itself, how much room its code and data
//! take, and the two things the apps page does to them — clearing an app's
//! data and uninstalling a user app. Everything works from the paths in a
//! [`Layout`], so the tests run on temporary directories and never touch a
//! phone's `/data`.
//!
//! Both changes are careful with the app directory: they never follow a
//! symlink, they only touch directories they have checked to be where an app's
//! files live, and uninstalling looks for the code directory before it
//! removes anything. A package whose code cannot be placed is left alone and
//! reported instead. The package manager's own records under
//! `/data/system` are only read: Android reconciles missing `/data/app`
//! entries on the next start.

use anyhow::{Context, Result, anyhow, bail, ensure};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

mod label;

/// Where the recovery finds installed apps and their files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// The code directories of installed apps: `/data/app`.
    pub app_root: PathBuf,
    /// The list of installed packages: `/data/system/packages.list`.
    pub list: PathBuf,
    /// The package manager's record, which also names code directories:
    /// `/data/system/packages.xml`. Optional: it is used where it can be read.
    pub xml: PathBuf,
    /// User 0's own data directories: `/data/user/0`.
    pub user0: PathBuf,
    /// User 0's device-encrypted data: `/data/user_de/0`.
    pub user_de0: PathBuf,
    /// `/data/data`, normally a symlink to `/data/user/0`; it is counted and
    /// cleared only where it is a real directory of its own.
    pub data_link: PathBuf,
    /// App data on shared storage: `/data/media/0/Android/data`.
    pub external_data: PathBuf,
    /// App expansion files on shared storage: `/data/media/0/Android/obb`.
    pub external_obb: PathBuf,
}

impl Layout {
    /// The data partition of the phone the recovery runs on.
    pub fn android() -> Layout {
        Layout {
            app_root: "/data/app".into(),
            list: "/data/system/packages.list".into(),
            xml: "/data/system/packages.xml".into(),
            user0: "/data/user/0".into(),
            user_de0: "/data/user_de/0".into(),
            data_link: "/data/data".into(),
            external_data: "/data/media/0/Android/data".into(),
            external_obb: "/data/media/0/Android/obb".into(),
        }
    }
}

/// One installed package and what it takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub package: String,
    /// The name the app's manifest gives itself, where its APK could be read;
    /// the package name stands in where none was read.
    pub label: Option<String>,
    pub uid: u32,
    /// A system app: listed as coming from the system image, running as a
    /// system uid, or keeping its code outside the app directory.
    pub system: bool,
    /// Where `packages.list` says the app came from: `@null`, `@system` or an
    /// installer package such as `com.xiaomi.market`.
    pub installer: String,
    /// The data directory `packages.list` names for it.
    pub data_dir: String,
    /// The code directories found under [`Layout::app_root`], from the
    /// directory names and `packages.xml`.
    pub code_dirs: Vec<PathBuf>,
    /// Apparent bytes of the code directories.
    pub code_size: u64,
    /// Apparent bytes of the app's data under `/data/user/0`,
    /// `/data/user_de/0` and a real `/data/data`.
    pub data_size: u64,
    /// Apparent bytes of the app's directories under `Android/data` and
    /// `Android/obb` on shared storage.
    pub external_size: u64,
}

impl App {
    /// The name the list and the app's page show: its own `android:label`,
    /// or the package name where its APK named none.
    pub fn display_name(&self) -> &str {
        self.label.as_deref().unwrap_or(&self.package)
    }

    /// Everything the app takes, as the list shows it.
    pub fn total_size(&self) -> u64 {
        self.code_size.saturating_add(self.data_size).saturating_add(self.external_size)
    }

    /// Whether the apps page may offer to uninstall it: a user app, not one
    /// listed as coming from the system image, and running as an app uid.
    pub fn uninstallable(&self) -> bool {
        !self.system && self.uid >= 10_000
    }

    /// The installer package, where `packages.list` names one.
    pub fn installer_name(&self) -> Option<&str> {
        let name = self.installer.as_str();
        (!name.is_empty() && !name.starts_with('@')).then_some(name)
    }
}

/// What clearing data or uninstalling removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// The apparent bytes of what was removed, counted before the removal.
    pub bytes: u64,
    /// The app directories the change touched.
    pub dirs: Vec<PathBuf>,
}

/// One line of `packages.list`, as the data partition keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub package: String,
    pub uid: u32,
    pub data_dir: String,
    /// The last field: `@system`, `@null`, or the installer package.
    pub source: String,
}

impl Listed {
    /// Whether the package is a system app: its source is the system image or
    /// it runs as a system uid.
    pub fn system(&self) -> bool {
        self.uid < 10_000 || self.source == "@system" || self.source.starts_with("@system:")
    }

    /// Whether a user may uninstall it: not a system app, and running as an
    /// app uid.
    pub fn uninstallable(&self) -> bool {
        !self.system() && self.uid >= 10_000
    }
}

/// The `codePath` and `resourcePath` `packages.xml` gives a package.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackageXml {
    pub code_path: Option<String>,
    pub resource_path: Option<String>,
}

impl PackageXml {
    fn paths(&self) -> impl Iterator<Item = &str> {
        self.code_path.iter().chain(self.resource_path.iter()).map(String::as_str)
    }
}

/// Whether `name` can be a package name, and so a directory name under the
/// data partition: ASCII letters, digits, underscores and dots, with no empty
/// part, so no path can climb out of the directories it is joined to.
pub fn valid_package(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && name.split('.').all(|part| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_'))
}

/// The packages in `packages.list`: the first field is the package, the
/// second its uid, the fourth its data directory and the last where it came
/// from. Lines that do not read as one are left out; the first line for a
/// package wins.
pub fn parse_list(text: &str) -> Vec<Listed> {
    let mut found: BTreeMap<String, Listed> = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 4 || !valid_package(fields[0]) {
            continue;
        }
        let Ok(uid) = fields[1].parse::<u32>() else { continue };
        let data_dir = fields[3].to_string();
        let source = if fields.len() >= 5 { fields[fields.len() - 1].to_string() } else { String::new() };
        found.entry(fields[0].to_string()).or_insert_with(|| Listed { package: fields[0].to_string(), uid, data_dir, source });
    }
    found.into_values().collect()
}

/// The `<package>` elements of `packages.xml`, by package name. Attributes are
/// read by hand so the crate needs no XML dependency; a file that does not
/// read as XML simply names no paths and the scan of `/data/app` stands in.
pub fn parse_xml(text: &str) -> BTreeMap<String, PackageXml> {
    let mut found: BTreeMap<String, PackageXml> = BTreeMap::new();
    let bytes = text.as_bytes();
    let mut from = 0;
    while let Some(open) = text[from..].find("<package") {
        let start = from + open;
        let mut at = start + "<package".len();
        from = at;
        // Only the element itself: `<packages>` and the rest are not it.
        if !matches!(bytes.get(at), Some(b' ' | b'\t' | b'\r' | b'\n' | b'>' | b'/')) {
            continue;
        }
        // The tag ends at the first `>` outside a quoted attribute.
        let mut quote: Option<u8> = None;
        let end = loop {
            let Some(&b) = bytes.get(at) else { break None };
            match quote {
                Some(q) if b == q => quote = None,
                Some(_) => {}
                None if b == b'"' || b == b'\'' => quote = Some(b),
                None if b == b'>' => break Some(at),
                None => {}
            }
            at += 1;
        };
        let Some(end) = end else { break };
        let attrs = &text[start + "<package".len()..end];
        from = end + 1;
        let mut name = None;
        let mut code_path = None;
        let mut resource_path = None;
        let mut rest = attrs;
        loop {
            rest = rest.trim_start();
            if rest.is_empty() || rest.starts_with('/') {
                break;
            }
            let Some(eq) = rest.find('=') else { break };
            // An attribute's name is the last word before its `=`.
            let key = rest[..eq].trim().rsplit(char::is_whitespace).next().unwrap_or("").trim();
            let after = rest[eq + 1..].trim_start();
            let Some(quote) = after.chars().next().filter(|ch| *ch == '"' || *ch == '\'') else { break };
            let after = &after[1..];
            let Some(close) = after.find(quote) else { break };
            let value = &after[..close];
            rest = &after[close + 1..];
            match key {
                "name" => name = Some(value.to_string()),
                "codePath" => code_path = Some(value.to_string()),
                "resourcePath" => resource_path = Some(value.to_string()),
                _ => {}
            }
        }
        let Some(name) = name else { continue };
        let entry = PackageXml { code_path, resource_path };
        found
            .entry(name)
            .and_modify(|known| {
                if entry.code_path.is_some() {
                    known.code_path.clone_from(&entry.code_path);
                }
                if entry.resource_path.is_some() {
                    known.resource_path.clone_from(&entry.resource_path);
                }
            })
            .or_insert(entry);
    }
    found
}

/// The `<package>` elements of `packages.xml`, which Android 14 keeps as ABX
/// binary XML (`ABX\0`) and earlier releases keep as text XML. A file in
/// neither form names no paths.
pub fn parse_packages(raw: &[u8]) -> BTreeMap<String, PackageXml> {
    if raw.starts_with(b"ABX\0") {
        return match android_abx::abx_to_xml(raw) {
            Ok(text) => parse_xml(&text),
            Err(_) => BTreeMap::new(),
        };
    }
    match std::str::from_utf8(raw) {
        Ok(text) => parse_xml(text),
        Err(_) => BTreeMap::new(),
    }
}

/// The installed apps, user apps first and each group by display name, with
/// the names their manifests give them and the sizes of their code and data.
///
/// Walking every app's data and reading its manifest on a phone with hundreds
/// of packages takes a while on one thread; the work is shared out over the
/// cores the phone has, so the pages open promptly. The result is in display
/// name order whatever the threads finish in.
pub fn scan(layout: &Layout) -> Result<Vec<App>> {
    let found = inspect(layout)?;
    let items: Vec<(&String, &Listed, Vec<PathBuf>, Vec<PathBuf>)> = found
        .listed
        .iter()
        .map(|(package, listed)| {
            (
                package,
                listed,
                found.code.get(package).cloned().unwrap_or_default(),
                found.label_roots.get(package).cloned().unwrap_or_default(),
            )
        })
        .collect();
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 8);
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<(usize, Result<App>)>> = Mutex::new(Vec::with_capacity(items.len()));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some((package, listed, code_dirs, label_roots)) = items.get(i) else { break };
                    let app = (|| -> Result<App> {
                        let code_size = sum_sizes(code_dirs)?;
                        let (internal, external) = data_dirs(layout, package, false)?;
                        let data_size = sum_sizes(&internal)?;
                        let external_size = sum_sizes(&external)?;
                        // A label that cannot be read is no reason to leave
                        // the app out: its package name stands in.
                        let label = label::resolve(package.as_str(), code_dirs, label_roots);
                        Ok(App {
                            package: (*package).clone(),
                            label,
                            uid: listed.uid,
                            system: listed.system() || found.outside.contains(*package),
                            installer: listed.source.clone(),
                            data_dir: listed.data_dir.clone(),
                            code_dirs: code_dirs.clone(),
                            code_size,
                            data_size,
                            external_size,
                        })
                    })();
                    results.lock().expect("the sizes are gathered").push((i, app));
                }
            });
        }
    });
    let mut gathered = results.into_inner().expect("the sizes are gathered");
    gathered.sort_by_key(|(i, _)| *i);
    let mut apps = Vec::with_capacity(gathered.len());
    for (_, app) in gathered {
        apps.push(app?);
    }
    apps.sort_by_cached_key(|app| (app.system, app.display_name().to_lowercase(), app.package.clone()));
    Ok(apps)
}

/// Clear the data of `package`, keeping the top-level app directories and
/// never touching its code. The copy under `/data/data` and the external
/// directories are cleared too where they are real directories of their own.
pub fn clear_data(layout: &Layout, package: &str) -> Result<Change> {
    ensure!(valid_package(package), "invalid package name {package:?}");
    let (internal, external) = data_dirs(layout, package, true)?;
    let mut targets = internal;
    targets.extend(external);
    let mut bytes: u64 = 0;
    for dir in &targets {
        bytes = bytes.saturating_add(dir_size(dir)?);
    }
    for dir in &targets {
        clear_contents(dir)?;
    }
    Ok(Change { bytes, dirs: targets })
}

/// Uninstall the user app `package`: remove its code directories under
/// `/data/app`, any code directory's parent the removal leaves empty, and its
/// data and external directories. `packages.xml` and `packages.list` are left
/// as they are for the package manager to reconcile on the next start.
///
/// Nothing is removed until the code directories have been identified and
/// checked: a system app, a package whose code is outside `/data/app`, one
/// whose code directory is missing or ambiguous, or one with an unexpected
/// symlink is refused with a reason and left untouched.
pub fn uninstall(layout: &Layout, package: &str) -> Result<Change> {
    ensure!(valid_package(package), "invalid package name {package:?}");
    let found = inspect(layout)?;
    let listed = found.listed.get(package).ok_or_else(|| anyhow!("{package} is not listed in {}", layout.list.display()))?;
    // A package whose code is not under /data/app is a system app whatever
    // its source says: it is never uninstalled from here.
    ensure!(
        !listed.system() && !found.outside.contains(package),
        "{package} is a system app and cannot be uninstalled"
    );
    ensure!(listed.uid >= 10_000, "{package} runs as uid {} and is not a user app", listed.uid);
    ensure!(
        !found.unsafe_.contains(package),
        "the code directories of {package} cannot be identified unambiguously; nothing was removed"
    );
    let code_dirs = found.code.get(package).cloned().unwrap_or_default();
    ensure!(
        !code_dirs.is_empty(),
        "no code directory for {package} was found under {}; nothing was removed",
        layout.app_root.display()
    );
    for dir in &code_dirs {
        check_code_dir(&layout.app_root, dir)?;
    }
    let (internal, external) = data_dirs(layout, package, true)?;
    let mut targets = code_dirs.clone();
    targets.extend(internal);
    targets.extend(external);
    // Count what goes before anything does, so a size that cannot be read
    // stops the uninstall with nothing removed.
    let mut bytes: u64 = 0;
    for dir in &targets {
        bytes = bytes.saturating_add(dir_size(dir)?);
    }
    // The code directories are what says the app is installed: remove them
    // first, then the parents they leave empty, then the app's data.
    let mut parents: BTreeSet<PathBuf> = BTreeSet::new();
    for dir in &code_dirs {
        remove_entry(dir)?;
        if let Some(parent) = dir.parent().filter(|parent| *parent != layout.app_root.as_path()) {
            parents.insert(parent.to_path_buf());
        }
    }
    for parent in parents {
        prune_parent(&parent)?;
    }
    for dir in &targets[code_dirs.len()..] {
        remove_entry(dir)?;
    }
    Ok(Change { bytes, dirs: targets })
}

/// What `scan` and `uninstall` both work out: the listed packages, where
/// each one's code is, and what could not be told.
struct Inspect {
    listed: BTreeMap<String, Listed>,
    /// Code directories that are safe to sum and to remove, by package.
    code: BTreeMap<String, Vec<PathBuf>>,
    /// Read-only APK files or folders that may hold an app's label, from
    /// `packages.xml`: system apps keep theirs outside the app directory.
    label_roots: BTreeMap<String, Vec<PathBuf>>,
    /// Packages whose `packages.xml` code is not under the app directory.
    outside: BTreeSet<String>,
    /// Packages whose code directories are unexpected: a symlink, a path that
    /// does not belong under the app directory, or a directory two packages
    /// claim. Neither summed nor removed.
    unsafe_: BTreeSet<String>,
}

/// How many read-only label sources one app is looked for in.
const MAX_LABEL_ROOTS: usize = 8;

fn remember_label_root(roots: &mut BTreeMap<String, Vec<PathBuf>>, package: &str, path: PathBuf) {
    let list = roots.entry(package.to_string()).or_default();
    if list.len() < MAX_LABEL_ROOTS && !list.contains(&path) {
        list.push(path);
    }
}

fn inspect(layout: &Layout) -> Result<Inspect> {
    let text = fs::read_to_string(&layout.list).with_context(|| format!("read {}", layout.list.display()))?;
    let listed: BTreeMap<String, Listed> = parse_list(&text).into_iter().map(|listed| (listed.package.clone(), listed)).collect();
    if listed.is_empty() {
        return Ok(Inspect {
            listed,
            code: BTreeMap::new(),
            label_roots: BTreeMap::new(),
            outside: BTreeSet::new(),
            unsafe_: BTreeSet::new(),
        });
    }
    let xml = fs::read(&layout.xml).ok().map(|raw| parse_packages(&raw)).unwrap_or_default();
    let mut xml_dirs: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    let mut label_roots: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    let mut outside = BTreeSet::new();
    let mut unsafe_: BTreeSet<String> = BTreeSet::new();
    for (package, entry) in &xml {
        if !listed.contains_key(package) {
            continue;
        }
        let mut inside = Vec::new();
        let mut saw_outside = false;
        for raw in entry.paths() {
            let path = PathBuf::from(raw);
            if has_dot_components(&path) {
                unsafe_.insert(package.clone());
                continue;
            }
            if under(&layout.app_root, &path).is_none() {
                saw_outside = true;
                // A system app's folder or APK is read only for its label;
                // a path that is not there names nothing.
                if let Ok(meta) = fs::symlink_metadata(&path)
                    && !meta.file_type().is_symlink()
                    && (meta.is_dir() || (meta.is_file() && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("apk"))))
                {
                    remember_label_root(&mut label_roots, package, path);
                }
                continue;
            }
            let meta = match fs::symlink_metadata(&path) {
                Ok(meta) => meta,
                // A code path already gone is no evidence either way; the
                // scan of the directory and the other records stand in.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e).with_context(|| format!("inspect {}", path.display())),
            };
            if meta.file_type().is_symlink() {
                unsafe_.insert(package.clone());
            } else if meta.is_dir() {
                inside.push(path);
            } else if meta.is_file() && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("apk")) {
                // An entry that names the APK itself: its directory is the
                // code directory, unless that is the app directory itself.
                if let Some(parent) = path.parent().filter(|parent| *parent != layout.app_root.as_path()) {
                    inside.push(parent.to_path_buf());
                } else {
                    unsafe_.insert(package.clone());
                }
            } else {
                unsafe_.insert(package.clone());
            }
        }
        if !inside.is_empty() {
            xml_dirs.insert(package.clone(), inside);
        } else if saw_outside {
            outside.insert(package.clone());
        }
    }
    // The directories under /data/app and the package each one's name names.
    let mut claims: BTreeMap<PathBuf, BTreeSet<String>> = BTreeMap::new();
    for (package, dirs) in &xml_dirs {
        for dir in dirs {
            claims.entry(dir.clone()).or_default().insert(package.clone());
        }
    }
    for (dir, owner) in scan_code_dirs(layout, &listed, &outside, &mut unsafe_)? {
        claims.entry(dir).or_default().insert(owner);
    }
    let mut code: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for (dir, claimants) in claims {
        // A directory only one package claims, standing where a code
        // directory may: that package's. Anything else is left out, and the
        // packages involved are not uninstalled from it.
        if claimants.len() == 1 && check_code_dir(&layout.app_root, &dir).is_ok() {
            if let Some(package) = claimants.into_iter().next() {
                code.entry(package).or_default().push(dir);
            }
        } else {
            unsafe_.extend(claimants);
        }
    }
    for dirs in code.values_mut() {
        dirs.sort();
        dirs.dedup();
    }
    Ok(Inspect { listed, code, label_roots, outside, unsafe_ })
}

/// The code directories directly under the app directory and under the
/// `~~...==` parents, with the package each one's name names. Symlinks are
/// not followed: one that looks like a package's code is marked unsafe
/// instead.
fn scan_code_dirs(
    layout: &Layout,
    listed: &BTreeMap<String, Listed>,
    outside: &BTreeSet<String>,
    unsafe_: &mut BTreeSet<String>,
) -> Result<Vec<(PathBuf, String)>> {
    let root = &layout.app_root;
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).with_context(|| format!("read {}", root.display())),
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.with_context(|| format!("read {}", root.display()))?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let meta = fs::symlink_metadata(&path).with_context(|| format!("inspect {}", path.display()))?;
        if meta.file_type().is_symlink() {
            if let Some(package) = match_package(&name, listed) {
                unsafe_.insert(package.to_string());
            }
            continue;
        }
        if !meta.is_dir() {
            // An APK directly under /data/app is an old layout that names no
            // directory to remove; a package that seems to have one is not
            // uninstalled from it.
            if let Some(stem) = name.strip_suffix(".apk")
                && let Some(package) = match_package(stem, listed)
            {
                unsafe_.insert(package.to_string());
            }
            continue;
        }
        if name.starts_with("~~") {
            let children = match fs::read_dir(&path) {
                Ok(children) => children,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e).with_context(|| format!("read {}", path.display())),
            };
            for child in children {
                let child = child.with_context(|| format!("read {}", path.display()))?;
                let child_path = child.path();
                let child_name = child.file_name().to_string_lossy().into_owned();
                let child_meta = fs::symlink_metadata(&child_path).with_context(|| format!("inspect {}", child_path.display()))?;
                if child_meta.file_type().is_symlink() {
                    if let Some(package) = match_package(&child_name, listed) {
                        unsafe_.insert(package.to_string());
                    }
                    continue;
                }
                if !child_meta.is_dir() {
                    continue;
                }
                if let Some(owner) = match_package(&child_name, listed)
                    && !outside.contains(owner)
                {
                    found.push((child_path, owner.to_string()));
                }
            }
        } else if let Some(owner) = match_package(&name, listed)
            && !outside.contains(owner)
        {
            found.push((path, owner.to_string()));
        }
    }
    Ok(found)
}

/// The installed package whose code directory `name` names, if one does; the
/// longest name wins where several start the directory's. A code directory
/// is the package's own name or it, a dash, and the random suffix Android
/// gives a code directory (`1`, or a longer base64-like run, usually padded
/// with `=`).
fn match_package<'a>(name: &str, listed: &'a BTreeMap<String, Listed>) -> Option<&'a str> {
    listed.keys().filter(|package| name_matches(name, package)).max_by_key(|package| package.len()).map(String::as_str)
}

fn name_matches(name: &str, package: &str) -> bool {
    if name == package {
        return true;
    }
    name.strip_prefix(package).and_then(|rest| rest.strip_prefix('-')).is_some_and(code_suffix)
}

fn code_suffix(suffix: &str) -> bool {
    if suffix.is_empty() || !suffix.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '=')) {
        return false;
    }
    if suffix.chars().all(|ch| ch.is_ascii_digit()) {
        return suffix.len() <= 8;
    }
    let core = suffix.trim_end_matches('=');
    let padding = suffix.len() - core.len();
    padding <= 2 && (core.len() >= 8 || (padding > 0 && core.len() >= 4))
}

/// Whether `path` names a directory in a place a code directory may be: the
/// app directory directly, or one `~~...==` parent below it, with every part
/// of the way a real directory and not a symlink.
fn check_code_dir(app_root: &Path, dir: &Path) -> Result<()> {
    ensure!(under(app_root, dir).is_some(), "{} is not under {}", dir.display(), app_root.display());
    real_dir(app_root)?;
    let rel = dir.strip_prefix(app_root).expect("checked to be under the app directory");
    let mut at = app_root.to_path_buf();
    for part in rel.components() {
        at.push(part);
        real_dir(&at)?;
    }
    let parent = dir.parent().expect("a code directory has a parent");
    let direct = parent == app_root;
    let under_random = parent.parent() == Some(app_root)
        && parent.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.starts_with("~~"));
    ensure!(direct || under_random, "{} is not in a code directory's place under {}", dir.display(), app_root.display());
    Ok(())
}

/// The app's data directories: those under `/data/user/0` and
/// `/data/user_de/0`, a real `/data/data` (a symlink to `/data/user/0` is
/// skipped, since that is counted there), and those under `Android/data` and
/// `Android/obb` on shared storage. With `strict`, a root or app directory
/// that is a symlink or not a directory is an error rather than skipped.
fn data_dirs(layout: &Layout, package: &str, strict: bool) -> Result<(Vec<PathBuf>, Vec<PathBuf>)> {
    let mut internal = Vec::new();
    let mut external = Vec::new();
    for root in [&layout.user0, &layout.user_de0] {
        if let Some(dir) = data_under(root, package, strict)? {
            internal.push(dir);
        }
    }
    // /data/data is normally a link to /data/user/0: only a real directory of
    // its own holds anything the other roots do not.
    match fs::symlink_metadata(&layout.data_link) {
        Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => {
            if let Some(dir) = data_under(&layout.data_link, package, strict)? {
                internal.push(dir);
            }
        }
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e).with_context(|| format!("inspect {}", layout.data_link.display())),
    }
    for root in [&layout.external_data, &layout.external_obb] {
        if let Some(dir) = data_under(root, package, strict)? {
            external.push(dir);
        }
    }
    dedupe(&mut internal);
    dedupe(&mut external);
    external.retain(|dir| !internal.contains(dir));
    Ok((internal, external))
}

fn data_under(root: &Path, package: &str, strict: bool) -> Result<Option<PathBuf>> {
    match fs::symlink_metadata(root) {
        Ok(meta) if meta.file_type().is_symlink() => {
            ensure!(!strict, "{} is a symlink; refusing to follow it", root.display());
            return Ok(None);
        }
        Ok(meta) if meta.is_dir() => {}
        Ok(_) => {
            ensure!(!strict, "{} is not a directory", root.display());
            return Ok(None);
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("inspect {}", root.display())),
    }
    let path = root.join(package);
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.file_type().is_symlink() => {
            ensure!(!strict, "{} is a symlink; refusing to follow it", path.display());
            Ok(None)
        }
        Ok(meta) if meta.is_dir() => Ok(Some(path)),
        Ok(_) => {
            ensure!(!strict, "{} is not a directory", path.display());
            Ok(None)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e).with_context(|| format!("inspect {}", path.display())),
    }
}

/// Drop directories that resolve to the same place, keeping the first.
fn dedupe(dirs: &mut Vec<PathBuf>) {
    let mut seen = BTreeSet::new();
    dirs.retain(|dir| seen.insert(fs::canonicalize(dir).unwrap_or_else(|_| dir.clone())));
}

fn sum_sizes(dirs: &[PathBuf]) -> Result<u64> {
    let mut bytes: u64 = 0;
    for dir in dirs {
        bytes = bytes.saturating_add(dir_size(dir)?);
    }
    Ok(bytes)
}

/// The apparent bytes of what `path` holds: files' sizes, directories gone
/// into, and symlinks not followed. A path already gone holds nothing.
fn dir_size(path: &Path) -> Result<u64> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e).with_context(|| format!("inspect {}", path.display())),
    };
    if meta.file_type().is_symlink() {
        return Ok(0);
    }
    if meta.is_file() {
        return Ok(meta.len());
    }
    if !meta.is_dir() {
        return Ok(0);
    }
    let mut bytes: u64 = 0;
    let entries = fs::read_dir(path).with_context(|| format!("read {}", path.display()))?;
    for entry in entries {
        let entry = entry.with_context(|| format!("read {}", path.display()))?;
        let child = entry.path();
        let child_meta = fs::symlink_metadata(&child).with_context(|| format!("inspect {}", child.display()))?;
        if child_meta.file_type().is_symlink() {
            continue;
        }
        if child_meta.is_dir() {
            bytes = bytes.saturating_add(dir_size(&child)?);
        } else if child_meta.is_file() {
            bytes = bytes.saturating_add(child_meta.len());
        }
    }
    Ok(bytes)
}

/// Remove what `dir` holds, keeping `dir` itself. Symlinks are unlinked, not
/// followed, and directories are emptied before they are removed.
fn clear_contents(dir: &Path) -> Result<()> {
    clear_contents_in(dir).with_context(|| format!("clear {}", dir.display()))
}

fn clear_contents_in(dir: &Path) -> Result<()> {
    let entries = fs::read_dir(dir).with_context(|| format!("read {}", dir.display()))?;
    let mut children = Vec::new();
    for entry in entries {
        children.push(entry.with_context(|| format!("read {}", dir.display()))?.path());
    }
    for child in children {
        remove_entry(&child)?;
    }
    Ok(())
}

/// Remove `path` without following a symlink: a symlink or file is unlinked,
/// a directory emptied and then removed.
fn remove_entry(path: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(path).with_context(|| format!("inspect {}", path.display()))?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        fs::remove_file(path).with_context(|| format!("remove {}", path.display()))
    } else {
        clear_contents_in(path)?;
        fs::remove_dir(path).with_context(|| format!("remove {}", path.display()))
    }
}

/// Remove a `~~...==` parent once the code directories under it have gone and
/// it holds nothing else.
fn prune_parent(parent: &Path) -> Result<()> {
    let mut entries = match fs::read_dir(parent) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e).with_context(|| format!("read {}", parent.display())),
    };
    if entries.next().is_none() {
        fs::remove_dir(parent).with_context(|| format!("remove {}", parent.display()))?;
    }
    Ok(())
}

/// Whether `path` is `root` or under it, by its parts alone: no `..` or `.`
/// may hide where it really goes.
fn under(root: &Path, path: &Path) -> Option<()> {
    if has_dot_components(path) {
        return None;
    }
    let rel = path.strip_prefix(root).ok()?;
    (!rel.as_os_str().is_empty()).then_some(())
}

fn has_dot_components(path: &Path) -> bool {
    path.components().any(|part| matches!(part, Component::ParentDir | Component::CurDir))
}

/// Whether `path` is a directory itself and not a link to one.
fn real_dir(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => bail!("{} is a symlink; refusing to follow it", path.display()),
        Ok(meta) if meta.is_dir() => Ok(()),
        Ok(_) => bail!("{} is not a directory", path.display()),
        Err(e) => Err(e).with_context(|| format!("inspect {}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout_at(root: &Path) -> Layout {
        Layout {
            app_root: root.join("app"),
            list: root.join("system/packages.list"),
            xml: root.join("system/packages.xml"),
            user0: root.join("user/0"),
            user_de0: root.join("user_de/0"),
            data_link: root.join("data"),
            external_data: root.join("media/0/Android/data"),
            external_obb: root.join("media/0/Android/obb"),
        }
    }

    /// A layout under a fresh temporary directory with its roots made.
    fn fresh() -> (tempfile::TempDir, Layout) {
        let tmp = tempfile::tempdir().expect("a temporary directory");
        let layout = layout_at(tmp.path());
        for dir in [&layout.app_root, &layout.user0, &layout.user_de0, &layout.external_data, &layout.external_obb] {
            fs::create_dir_all(dir).unwrap_or_else(|e| panic!("make {}: {e}", dir.display()));
        }
        fs::create_dir_all(layout.list.parent().expect("the list has a folder")).unwrap();
        (tmp, layout)
    }

    fn put(path: &Path, bytes: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap_or_else(|e| panic!("make {}: {e}", parent.display()));
        }
        fs::write(path, bytes).unwrap_or_else(|e| panic!("write {}: {e}", path.display()));
    }

    #[cfg(unix)]
    fn link(target: &Path, at: &Path) {
        if let Some(parent) = at.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        std::os::unix::fs::symlink(target, at).unwrap_or_else(|e| panic!("link {} -> {}: {e}", at.display(), target.display()));
    }

    fn list_line(package: &str, uid: u32, source: &str) -> String {
        format!("{package} {uid} 0 /data/user/0/{package} default:targetSdkVersion=30 3002,3003,3001 0 1 1 {source}\n")
    }

    fn write_list(layout: &Layout, lines: &[String]) {
        put(&layout.list, lines.concat().as_bytes());
    }

    fn write_xml(layout: &Layout, entries: &[(&str, &str)]) {
        let mut xml = String::from("<?xml version='1.0' encoding='utf-8' standalone='yes' ?>\n<packages>\n");
        for (package, code) in entries {
            xml.push_str(&format!("<package name=\"{package}\" codePath=\"{code}\" resourcePath=\"{code}\" userId=\"0\" />\n"));
        }
        xml.push_str("</packages>\n");
        put(&layout.xml, xml.as_bytes());
    }

    /// A path under the app directory, as packages.xml would name it.
    fn app_path(layout: &Layout, rel: &str) -> String {
        layout.app_root.join(rel).display().to_string()
    }

    #[test]
    fn the_package_list_names_packages_uids_data_directories_and_sources() {
        let text = "\
com.quark.browser 10298 0 /data/user/0/com.quark.browser default:targetSdkVersion=30 3002,3003,3001 0 1210 1 com.xiaomi.market
com.miui.screenrecorder 1000 0 /data/user/0/com.miui.screenrecorder platform:privapp:targetSdkVersion=31 3003 0 1 1 @null
com.android.cts.priv.ctsshim 10238 0 /data/user/0/com.android.cts.priv.ctsshim default:privapp:targetSdkVersion=28 none 0 34 1 @system
com.broken
not a line at all
com.bad/name 10299 0 /data/user/0/com.bad/name default 3003 0 1 1 com.xiaomi.market
com.bad.uid notanumber 0 /data/user/0/com.bad.uid default 3003 0 1 1 com.xiaomi.market
com.quark.browser 9999 0 /data/user/0/com.quark.browser default 3003 0 1 1 @system
";
        let listed = parse_list(text);
        let by = |name: &str| listed.iter().find(|l| l.package == name).unwrap_or_else(|| panic!("{name} listed"));
        assert_eq!(listed.iter().map(|l| l.package.as_str()).collect::<Vec<_>>(), ["com.android.cts.priv.ctsshim", "com.miui.screenrecorder", "com.quark.browser"]);
        let quark = by("com.quark.browser");
        assert_eq!((quark.uid, quark.data_dir.as_str(), quark.source.as_str()), (10298, "/data/user/0/com.quark.browser", "com.xiaomi.market"));
        assert!(!quark.system() && quark.uninstallable(), "the first line for a package wins");
        assert_eq!(by("com.miui.screenrecorder").source, "@null");
        assert!(by("com.miui.screenrecorder").system(), "a system uid is a system app");
        let cts = by("com.android.cts.priv.ctsshim");
        assert_eq!((cts.uid, cts.source.as_str()), (10238, "@system"));
        assert!(cts.system() && !cts.uninstallable(), "a source of @system is a system app");
        assert!(listed.iter().all(|l| l.package != "com.bad.uid"), "a uid that does not read is left out");
        assert!(listed.iter().all(|l| l.package != "not"), "a line whose uid does not read is left out");
    }

    #[test]
    fn a_package_name_is_only_letters_digits_underscores_and_dots() {
        for good in ["com.example", "android", "com.Quark_1.browser", "a.b.c", "com.google.android.trichromelibrary_123"] {
            assert!(valid_package(good), "{good:?}");
        }
        for bad in ["", ".", "..", "com/foo", "com.foo/..", "com..foo", ".com.foo", "com.foo.", "com.foo bar", "com.foo\nx", "@system", "com.foo\\bar"] {
            assert!(!valid_package(bad), "{bad:?}");
        }
    }

    #[test]
    fn the_package_xml_names_code_paths() {
        let xml = "<?xml version='1.0' encoding='utf-8' standalone='yes' ?>\n\
<packages>\n\
  <package name=\"com.foo\" codePath=\"/data/app/~~a==/com.foo-b==\" resourcePath=\"/data/app/~~a==/com.foo-b==\" userId=\"10298\" />\n\
  <updated-package name=\"com.stale\" codePath=\"/data/app/~~x==/com.stale-y==\" />\n\
  <package name=\"com.bar\" codePath=\"/data/app/~~a==/com.bar-c==\" />\n\
  <package name=\"com.baz\" resourcePath=\"/system/framework/baz.apk\" />\n\
</packages>\n";
        let parsed = parse_xml(xml);
        assert_eq!(parsed.len(), 3, "only <package> elements: {parsed:?}");
        let foo = &parsed["com.foo"];
        assert_eq!(foo.code_path.as_deref(), Some("/data/app/~~a==/com.foo-b=="));
        assert_eq!(foo.resource_path.as_deref(), Some("/data/app/~~a==/com.foo-b=="));
        assert_eq!(parsed["com.bar"].code_path.as_deref(), Some("/data/app/~~a==/com.bar-c=="));
        assert_eq!(parsed["com.bar"].resource_path, None);
        assert_eq!(parsed["com.baz"].code_path, None);
        assert_eq!(parsed["com.baz"].resource_path.as_deref(), Some("/system/framework/baz.apk"));
        assert!(parse_xml("").is_empty());
        assert!(parse_xml("<packages></packages>").is_empty());
    }

    #[test]
    fn packages_xml_is_read_as_text_and_as_abx() {
        let xml = b"<?xml version='1.0' encoding='utf-8' standalone='yes' ?>\n<packages>\n  <package name=\"com.foo\" codePath=\"/system/app/Foo/Foo.apk\" />\n</packages>\n";
        let plain = parse_packages(xml);
        assert_eq!(plain["com.foo"].code_path.as_deref(), Some("/system/app/Foo/Foo.apk"));
        // Android 14 writes packages.xml as ABX; the real file can be handed
        // to this test with SKYWARD_PACKAGES_XML (for example a pulled copy).
        if let Some(path) = std::env::var_os("SKYWARD_PACKAGES_XML") {
            let raw = fs::read(path).expect("read the pulled packages.xml");
            let abx = parse_packages(&raw);
            assert!(abx.get("com.tencent.mobileqq").is_some_and(|package| package.code_path.is_some()), "ABX packages.xml names code paths");
        }
        assert!(parse_packages(b"not xml at all").is_empty());
        assert!(parse_packages(b"ABX\0").is_empty());
    }

    #[test]
    fn the_app_sizes_are_summed_from_the_code_and_data_directories() {
        let (_tmp, layout) = fresh();
        // Two code directories for one package, one under each random parent;
        // an old-layout directory directly under the app directory; a split.
        put(&layout.app_root.join("~~P1==/com.userone-AbCdEf12==/base.apk"), &[b'x'; 100]);
        put(&layout.app_root.join("~~P1==/com.userone-AbCdEf12==/lib/arm64/libx.so"), &[b'x'; 50]);
        put(&layout.app_root.join("~~P2==/com.userone-ZzYyXx98==/base.apk"), &[b'x'; 30]);
        put(&layout.app_root.join("com.legacy-1/base.apk"), &[b'x'; 20]);
        put(&layout.app_root.join("~~P1==/com.sysapp-QqWwEe12==/base.apk"), &[b'x'; 40]);
        put(&layout.app_root.join("~~P3==/com.split-AsDfGh34==/base.apk"), &[b'x'; 60]);
        put(&layout.app_root.join("~~P3==/com.split-AsDfGh34==/split_config.arm64.apk"), &[b'x'; 10]);
        write_list(
            &layout,
            &[
                list_line("com.userone", 10298, "com.xiaomi.market"),
                list_line("com.legacy", 10300, "@null"),
                list_line("com.sysapp", 1000, "@null"),
                list_line("com.split", 10301, "com.android.vending"),
            ],
        );
        // Data: user 0 and device-encrypted data, external data and expansion
        // files, and /data/data as the real directory it is here.
        put(&layout.user0.join("com.userone/files/db"), &[b'x'; 10]);
        put(&layout.user0.join("com.userone/cache/x"), &[b'x'; 5]);
        put(&layout.user_de0.join("com.userone/foo"), &[b'x'; 7]);
        put(&layout.data_link.join("com.userone/real"), &[b'x'; 3]);
        put(&layout.external_data.join("com.userone/a"), &[b'x'; 11]);
        put(&layout.external_obb.join("com.userone/b"), &[b'x'; 13]);
        put(&layout.user0.join("com.split/files/s"), &[b'x'; 4]);

        let apps = scan(&layout).expect("the apps are read");
        assert_eq!(
            apps.iter().map(|a| a.package.as_str()).collect::<Vec<_>>(),
            ["com.legacy", "com.split", "com.userone", "com.sysapp"],
            "user apps first, each group by name"
        );
        let by = |name: &str| apps.iter().find(|a| a.package == name).unwrap_or_else(|| panic!("{name} listed"));
        let one = by("com.userone");
        assert_eq!(one.uid, 10298);
        assert!(!one.system && one.uninstallable());
        assert_eq!(one.code_dirs, [layout.app_root.join("~~P1==/com.userone-AbCdEf12=="), layout.app_root.join("~~P2==/com.userone-ZzYyXx98==")]);
        assert_eq!((one.code_size, one.data_size, one.external_size), (180, 25, 24));
        assert_eq!(one.total_size(), 229);
        assert_eq!(one.installer_name(), Some("com.xiaomi.market"));
        assert_eq!(by("com.legacy").code_size, 20, "the old layout's directory");
        assert_eq!(by("com.legacy").installer_name(), None, "@null names no installer");
        assert_eq!((by("com.split").code_size, by("com.split").data_size), (70, 4));
        let sys = by("com.sysapp");
        assert!(sys.system && !sys.uninstallable(), "a system uid is a system app");
        assert_eq!(sys.code_size, 40);
    }

    #[test]
    fn a_package_whose_code_is_outside_the_app_directory_is_a_system_app() {
        let (_tmp, layout) = fresh();
        put(&layout.app_root.join("~~P1==/com.foo-AbCdEf12==/base.apk"), &[b'x'; 10]);
        write_list(&layout, &[list_line("com.foo", 10300, "@null")]);
        write_xml(&layout, &[("com.foo", "/system/priv-app/Foo/Foo.apk")]);
        let apps = scan(&layout).expect("the apps are read");
        let foo = &apps[0];
        assert!(foo.system, "code outside /data/app: {foo:?}");
        assert!(!foo.uninstallable());
        assert!(foo.code_dirs.is_empty());
        assert_eq!(foo.code_size, 0);
        let err = uninstall(&layout, "com.foo").expect_err("a system app is not uninstalled");
        assert!(format!("{err:#}").contains("system app"), "{err:#}");
        assert!(layout.app_root.join("~~P1==/com.foo-AbCdEf12==/base.apk").is_file(), "nothing was removed");
    }

    #[test]
    fn a_code_directory_the_xml_names_is_found_even_when_its_name_does_not_match() {
        let (_tmp, layout) = fresh();
        put(&layout.app_root.join("~~P1==/something-custom-name==/base.apk"), &[b'x'; 12]);
        write_list(&layout, &[list_line("com.weird", 10300, "@null")]);
        write_xml(&layout, &[("com.weird", &app_path(&layout, "~~P1==/something-custom-name=="))]);
        let apps = scan(&layout).expect("the apps are read");
        assert_eq!(apps[0].code_dirs, [layout.app_root.join("~~P1==/something-custom-name==")]);
        assert_eq!(apps[0].code_size, 12);
        let change = uninstall(&layout, "com.weird").expect("the app is uninstalled");
        assert_eq!(change.bytes, 12);
        assert!(!layout.app_root.join("~~P1==/something-custom-name==").exists());
        assert!(!layout.app_root.join("~~P1==").exists(), "the empty parent goes too");
    }

    #[test]
    fn clearing_data_keeps_the_top_level_directories_and_the_code() {
        let (_tmp, layout) = fresh();
        let code = layout.app_root.join("~~P1==/com.foo-AbCdEf12==/base.apk");
        put(&code, &[b'x'; 100]);
        put(&layout.user0.join("com.foo/files/a"), b"0123456789");
        put(&layout.user0.join("com.foo/cache/sub/b"), b"12345");
        put(&layout.user_de0.join("com.foo/foo"), b"1234567");
        put(&layout.data_link.join("com.foo/real"), b"123");
        put(&layout.external_data.join("com.foo/e"), b"1234");
        put(&layout.external_obb.join("com.foo/o"), b"123456");
        write_list(&layout, &[list_line("com.foo", 10300, "com.xiaomi.market")]);
        write_xml(&layout, &[("com.foo", &app_path(&layout, "~~P1==/com.foo-AbCdEf12=="))]);
        let list_before = fs::read(&layout.list).unwrap();
        let xml_before = fs::read(&layout.xml).unwrap();

        let change = clear_data(&layout, "com.foo").expect("the data is cleared");
        assert_eq!(change.bytes, 10 + 5 + 7 + 3 + 4 + 6);
        for dir in [&layout.user0, &layout.user_de0, &layout.data_link, &layout.external_data, &layout.external_obb] {
            let app = dir.join("com.foo");
            assert!(app.is_dir(), "{} is kept", app.display());
            assert_eq!(fs::read_dir(&app).unwrap().count(), 0, "{} is empty", app.display());
        }
        assert!(code.is_file(), "the code is left alone");
        assert_eq!(fs::read(&layout.list).unwrap(), list_before);
        assert_eq!(fs::read(&layout.xml).unwrap(), xml_before);
        // A package with no data directories left is already clear.
        let none = clear_data(&layout, "com.never").expect("nothing to clear");
        assert_eq!(none, Change { bytes: 0, dirs: Vec::new() });
    }

    #[cfg(unix)]
    #[test]
    fn clearing_data_refuses_a_symlinked_app_directory() {
        let (_tmp, layout) = fresh();
        let target = layout.user0.join("elsewhere");
        put(&target.join("keep"), &[b'x'; 9]);
        link(&target, &layout.user0.join("com.foo"));
        let err = clear_data(&layout, "com.foo").expect_err("a symlink is not followed");
        assert!(format!("{err:#}").contains("symlink"), "{err:#}");
        assert!(layout.user0.join("com.foo").symlink_metadata().unwrap().file_type().is_symlink(), "the link is left");
        assert!(target.join("keep").is_file(), "what it pointed to is untouched");
    }

    #[test]
    fn uninstalling_a_user_app_removes_its_code_data_and_the_parents_it_empties() {
        let (_tmp, layout) = fresh();
        let code = layout.app_root.join("~~P1==/com.foo-AbCdEf12==/base.apk");
        let other = layout.app_root.join("~~P1==/com.other-ZzYyXx98==/base.apk");
        let alone = layout.app_root.join("~~P2==/com.foo-QqWwEe34==/base.apk");
        put(&code, &[b'x'; 1000]);
        put(&other, &[b'x'; 20]);
        put(&alone, &[b'x'; 200]);
        put(&layout.user0.join("com.foo/files/a"), &[b'x'; 10]);
        put(&layout.user_de0.join("com.foo/foo"), &[b'x'; 5]);
        put(&layout.external_data.join("com.foo/e"), &[b'x'; 4]);
        put(&layout.external_obb.join("com.foo/o"), &[b'x'; 6]);
        put(&layout.user0.join("com.other/data"), &[b'x'; 7]);
        write_list(&layout, &[list_line("com.foo", 10300, "com.xiaomi.market"), list_line("com.other", 10301, "com.xiaomi.market")]);
        write_xml(
            &layout,
            &[
                ("com.foo", &app_path(&layout, "~~P1==/com.foo-AbCdEf12==")),
                ("com.other", &app_path(&layout, "~~P1==/com.other-ZzYyXx98==")),
            ],
        );
        let list_before = fs::read(&layout.list).unwrap();
        let xml_before = fs::read(&layout.xml).unwrap();

        let change = uninstall(&layout, "com.foo").expect("the app is uninstalled");
        assert_eq!(change.bytes, 1000 + 200 + 10 + 5 + 4 + 6);
        assert!(!code.exists() && !alone.exists(), "all of the app's code is gone");
        assert!(!layout.app_root.join("~~P2==").exists(), "the parent it alone held is gone");
        assert!(other.is_file(), "another app under the same parent is untouched");
        assert!(layout.app_root.join("~~P1==").is_dir(), "a parent that still holds an app stays");
        assert!(!layout.user0.join("com.foo").exists(), "the data directory is gone whole");
        assert!(!layout.user_de0.join("com.foo").exists());
        assert!(!layout.external_data.join("com.foo").exists());
        assert!(!layout.external_obb.join("com.foo").exists());
        assert!(layout.user0.join("com.other/data").is_file(), "another app's data is untouched");
        assert_eq!(fs::read(&layout.list).unwrap(), list_before, "packages.list is not rewritten");
        assert_eq!(fs::read(&layout.xml).unwrap(), xml_before, "packages.xml is not rewritten");
        // The package manager still lists the app until it reconciles its
        // records on the next start; its code and data are already gone.
        let left = scan(&layout).expect("the list reads again");
        assert_eq!(left.iter().map(|a| a.package.as_str()).collect::<Vec<_>>(), ["com.foo", "com.other"]);
        let foo = left.iter().find(|a| a.package == "com.foo").expect("still listed");
        assert!(foo.code_dirs.is_empty() && foo.code_size == 0 && foo.data_size == 0 && foo.external_size == 0);
        assert_eq!(left.iter().find(|a| a.package == "com.other").expect("the other app").code_dirs, [layout.app_root.join("~~P1==/com.other-ZzYyXx98==")]);
    }

    #[test]
    fn uninstalling_refuses_a_system_app_a_system_uid_or_a_package_not_listed() {
        let (_tmp, layout) = fresh();
        let code = layout.app_root.join("~~P1==/com.sys-AbCdEf12==/base.apk");
        put(&code, &[b'x'; 10]);
        let data = layout.user0.join("com.sys/keep");
        put(&data, &[b'x'; 5]);
        write_list(
            &layout,
            &[
                list_line("com.sys", 10238, "@system"),
                list_line("com.uid", 1000, "@null"),
                list_line("com.user", 10298, "com.xiaomi.market"),
            ],
        );
        write_xml(&layout, &[("com.sys", &app_path(&layout, "~~P1==/com.sys-AbCdEf12=="))]);
        for package in ["com.sys", "com.uid"] {
            let err = uninstall(&layout, package).expect_err("a system app is not uninstalled");
            assert!(format!("{err:#}").contains("system app"), "{package}: {err:#}");
        }
        let err = uninstall(&layout, "com.notlisted").expect_err("a package not listed is not uninstalled");
        assert!(format!("{err:#}").contains("not listed"), "{err:#}");
        assert!(code.is_file() && data.is_file(), "nothing was removed");
    }

    #[test]
    fn uninstalling_refuses_when_the_code_cannot_be_identified_and_deletes_nothing() {
        let (_tmp, layout) = fresh();
        let data = layout.user0.join("com.foo/files/a");
        put(&data, &[b'x'; 10]);
        write_list(&layout, &[list_line("com.foo", 10300, "com.xiaomi.market")]);
        let err = uninstall(&layout, "com.foo").expect_err("no code directory is a refusal");
        assert!(format!("{err:#}").contains("no code directory"), "{err:#}");
        assert!(data.is_file(), "the data is left");

        // Two packages where a directory could be either's: the longest name
        // takes the directory, so the shorter one has no code directory.
        let dir = layout.app_root.join("~~P1==/com.foobar-ZzYyXx98==/base.apk");
        put(&dir, &[b'x'; 10]);
        write_list(
            &layout,
            &[list_line("com.foo", 10300, "com.xiaomi.market"), list_line("com.foobar", 10301, "com.xiaomi.market")],
        );
        let apps = scan(&layout).expect("the apps are read");
        let by = |name: &str| apps.iter().find(|a| a.package == name).unwrap();
        assert!(by("com.foo").code_dirs.is_empty(), "the longer package's directory is not the shorter one's");
        assert_eq!(by("com.foobar").code_dirs, [layout.app_root.join("~~P1==/com.foobar-ZzYyXx98==")]);
        let err = uninstall(&layout, "com.foo").expect_err("no code directory is a refusal");
        assert!(format!("{err:#}").contains("no code directory"), "{err:#}");
        assert!(dir.is_file() && data.is_file(), "nothing was removed");
        uninstall(&layout, "com.foobar").expect("the package that owns the directory is uninstalled");
    }

    #[test]
    fn uninstalling_refuses_a_directory_two_packages_claim() {
        let (_tmp, layout) = fresh();
        let dir = layout.app_root.join("~~P1==/com.foobar-ZzYyXx98==/base.apk");
        put(&dir, &[b'x'; 10]);
        put(&layout.user0.join("com.foo/keep"), &[b'x'; 5]);
        write_list(
            &layout,
            &[list_line("com.foo", 10300, "com.xiaomi.market"), list_line("com.foobar", 10301, "com.xiaomi.market")],
        );
        // The package manager's record says the directory belongs to com.foo,
        // while its name names com.foobar.
        write_xml(&layout, &[("com.foo", &app_path(&layout, "~~P1==/com.foobar-ZzYyXx98=="))]);
        for package in ["com.foo", "com.foobar"] {
            let err = uninstall(&layout, package).expect_err("an ambiguous code directory is a refusal");
            assert!(format!("{err:#}").contains("unambiguously"), "{package}: {err:#}");
        }
        assert!(dir.is_file() && layout.user0.join("com.foo/keep").is_file(), "nothing was removed");
    }

    #[test]
    fn uninstalling_refuses_a_code_directory_out_of_place_or_a_symlink() {
        let (_tmp, layout) = fresh();
        write_list(&layout, &[list_line("com.foo", 10300, "com.xiaomi.market")]);
        // A code directory not directly under /data/app or a ~~ parent.
        let odd = layout.app_root.join("elsewhere/com.foo-AbCdEf12==/base.apk");
        put(&odd, &[b'x'; 10]);
        write_xml(&layout, &[("com.foo", &app_path(&layout, "elsewhere/com.foo-AbCdEf12=="))]);
        let err = uninstall(&layout, "com.foo").expect_err("a code directory out of place is a refusal");
        assert!(format!("{err:#}").contains("unambiguously"), "{err:#}");
        assert!(odd.is_file(), "nothing was removed");
        assert!(!layout.user0.join("com.foo").exists());

        // A symlinked code directory is not followed.
        let (_tmp2, layout) = fresh();
        let real = layout.app_root.join("~~P1==/real-code");
        put(&real.join("base.apk"), &[b'x'; 10]);
        write_list(&layout, &[list_line("com.bar", 10300, "com.xiaomi.market")]);
        #[cfg(unix)]
        {
            link(&real, &layout.app_root.join("~~P1==/com.bar-AbCdEf12=="));
            let err = uninstall(&layout, "com.bar").expect_err("a symlinked code directory is a refusal");
            assert!(format!("{err:#}").contains("unambiguously") || format!("{err:#}").contains("symlink"), "{err:#}");
            assert!(real.join("base.apk").is_file(), "the target is untouched");
            assert!(layout.app_root.join("~~P1==/com.bar-AbCdEf12==").symlink_metadata().unwrap().file_type().is_symlink());
        }
    }

    #[test]
    fn an_invalid_package_name_removes_nothing() {
        let (_tmp, layout) = fresh();
        let keep = layout.app_root.join("~~P1==/com.foo-AbCdEf12==/base.apk");
        put(&keep, &[b'x'; 10]);
        put(&layout.user0.join("com.foo/keep"), &[b'x'; 5]);
        for bad in ["", "..", "com.foo/../com.foo", "com.foo/../../etc", "com.foo\n", "@system"] {
            assert!(clear_data(&layout, bad).is_err(), "{bad:?}");
            assert!(uninstall(&layout, bad).is_err(), "{bad:?}");
        }
        assert!(keep.is_file() && layout.user0.join("com.foo/keep").is_file(), "nothing was removed");
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_inside_app_directories_are_not_followed_or_counted() {
        let (_tmp, layout) = fresh();
        let outside = layout.user0.join("outside");
        put(&outside.join("big"), &[b'x'; 5000]);
        let code = layout.app_root.join("~~P1==/com.foo-AbCdEf12==");
        put(&code.join("base.apk"), &[b'x'; 100]);
        link(&outside.join("big"), &code.join("link"));
        link(&outside.join("big"), &layout.user0.join("com.foo/link"));
        put(&layout.user0.join("com.foo/files/a"), &[b'x'; 10]);
        // /data/data is a link to /data/user/0, as on the phone: counted once.
        link(&layout.user0, &layout.data_link);
        write_list(&layout, &[list_line("com.foo", 10300, "com.xiaomi.market")]);

        let apps = scan(&layout).expect("the apps are read");
        assert_eq!((apps[0].code_size, apps[0].data_size), (100, 10), "links are not followed into the target's bytes");
        let change = clear_data(&layout, "com.foo").expect("the data is cleared");
        assert_eq!(change.bytes, 10);
        assert!(outside.join("big").is_file(), "what a link pointed to is untouched");
        assert!(!layout.user0.join("com.foo/link").exists() && !layout.user0.join("com.foo/files").exists());
        assert!(layout.user0.join("com.foo").is_dir(), "the app's own directory is kept");
        assert!(code.join("base.apk").is_file() && code.join("link").symlink_metadata().unwrap().file_type().is_symlink());
    }

    #[cfg(unix)]
    #[test]
    fn uninstalling_with_data_data_a_link_removes_the_data_once() {
        let (_tmp, layout) = fresh();
        put(&layout.app_root.join("~~P1==/com.foo-AbCdEf12==/base.apk"), &[b'x'; 100]);
        put(&layout.user0.join("com.foo/data"), &[b'x'; 10]);
        link(&layout.user0, &layout.data_link);
        write_list(&layout, &[list_line("com.foo", 10300, "com.xiaomi.market")]);
        let change = uninstall(&layout, "com.foo").expect("the app is uninstalled");
        assert_eq!(change.bytes, 110, "the linked data is counted once");
        assert!(!layout.user0.join("com.foo").exists());
        assert!(layout.user0.is_dir() && layout.data_link.symlink_metadata().unwrap().file_type().is_symlink());
        assert!(!layout.app_root.join("~~P1==").exists());
    }
}
