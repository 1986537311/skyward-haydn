//! The name an installed app gives itself: `android:label` from the binary
//! `AndroidManifest.xml` in its APK, and the string resource that label points
//! at in `resources.arsc`.
//!
//! Only those two entries are read from an APK, each bounded, so a malformed
//! or enormous package cannot hold the scan. A literal label needs no
//! resource table; a resource label is looked up by its id (following
//! references) and the `zh-CN`/`zh-Hans` configuration is preferred, then the
//! default one, then any other Chinese, then any other configuration. Callers
//! fall back to the package name when this returns `None`.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use zip::ZipArchive;

/// The namespace `android:label` lives in.
const ANDROID_NS: &str = "http://schemas.android.com/apk/res/android";
/// The resource id of `android:label` in the framework's resource map.
const ANDROID_LABEL_ID: u32 = 0x0101_0001;

/// The most APK files one app's label is looked for in: its base, its splits,
/// and any read-only system code path `packages.xml` names.
const MAX_APKS: usize = 32;
/// How many manifests are read before giving up on finding one that names the
/// app: the base first, then splits where it names none.
const MAX_MANIFESTS: usize = 8;
/// How many resource tables are read beyond the manifest's own: the base's
/// and the splits that could carry `zh-CN`/`zh-Hans`.
const MAX_EXTRA_TABLES: usize = 12;
/// Bounds on a decompressed manifest and resource table.
const MAX_MANIFEST: u64 = 8 << 20;
const MAX_TABLE: u64 = 64 << 20;
/// Bounds on a string pool and the strings read from it.
const MAX_STRING_BYTES: usize = 16 * 1024;
const MAX_STRING_UNITS: usize = 4096;
/// The longest label kept; one longer is cut and ends in an ellipsis.
const MAX_LABEL_CHARS: usize = 128;
/// Bounds on chunk walks and reference chains, for malformed files.
const MAX_CHUNKS: usize = 200_000;
const MAX_REFS: usize = 8;

/// What `android:label` on the manifest's `<application>` names.
#[derive(Clone, Debug, PartialEq, Eq)]
enum LabelSpec {
    /// The label itself, in the manifest's own string pool.
    Literal(String),
    /// A `0xpptteeee` resource id in a resource table.
    Reference(u32),
}

/// The app's display name from its APKs, or `None` where none names it.
///
/// `code_dirs` are the app's code directories under `/data/app` (each may
/// hold `base.apk` and split APKs); `extra_roots` are read-only code paths
/// `packages.xml` names outside `/data/app` (an APK file or the folder of a
/// system app). Nothing is written and a bad APK simply yields `None`.
pub(crate) fn resolve(package: &str, code_dirs: &[PathBuf], extra_roots: &[PathBuf]) -> Option<String> {
    let candidates = candidates(package, code_dirs, extra_roots);
    if candidates.is_empty() {
        return None;
    }
    // The manifest that names the app: the base APK's first, else a split's.
    let mut spec: Option<(usize, LabelSpec)> = None;
    for (at, apk) in candidates.iter().take(MAX_MANIFESTS).enumerate() {
        if let Some(found) = manifest_spec(apk) {
            spec = Some((at, found));
            break;
        }
    }
    let (spec_at, spec) = spec?;
    match spec {
        LabelSpec::Literal(text) => clean_label(&text),
        LabelSpec::Reference(rid) => {
            // The manifest's own APK's table first, then the others. A base
            // default label is kept unless a split has a Chinese one; where
            // the base names none, every candidate can supply it.
            let mut order: Vec<usize> = Vec::with_capacity(candidates.len());
            order.push(spec_at);
            order.extend((0..candidates.len()).filter(|&i| i != spec_at));
            let mut best: Option<(u8, String)> = None;
            let mut extra_tables = 0usize;
            for i in order {
                let apk = &candidates[i];
                let primary = i == spec_at || i == 0;
                if let Some((rank, _)) = &best {
                    if *rank == 0 {
                        break;
                    }
                    // Only a zh-named split can beat a default label, or a
                    // non-primary candidate beat a worse one.
                    if *rank <= 1 && !primary && !zh_hint(apk) {
                        continue;
                    }
                }
                if !primary {
                    if extra_tables >= MAX_EXTRA_TABLES {
                        break;
                    }
                    extra_tables += 1;
                }
                let Some(table) = read_table(apk) else { continue };
                let Some((rank, label)) = resolve_table(&table, rid) else { continue };
                if best.as_ref().is_none_or(|(best_rank, _)| rank < *best_rank) {
                    best = Some((rank, label));
                }
            }
            best.map(|(_, label)| label)
        }
    }
}

/// The APK files of the app, most likely to name it first: its `base.apk`s,
/// the APKs of any read-only code path, then its splits with the `zh` ones
/// first.
fn candidates(package: &str, code_dirs: &[PathBuf], extra_roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut bases = Vec::new();
    let mut extras = Vec::new();
    let mut splits = Vec::new();
    for dir in code_dirs {
        let mut files = apk_files(dir);
        files.sort_by(|a, b| a.1.cmp(&b.1));
        for (path, name) in files {
            if name == "base.apk" {
                bases.push(path);
            } else {
                splits.push(path);
            }
        }
    }
    for root in extra_roots {
        let mut files = apk_files(root);
        files.sort_by(|a, b| {
            let key = |name: &str| {
                let wanted = format!("{package}.apk");
                let own = name.eq_ignore_ascii_case(&wanted);
                (u8::from(!own), name.to_ascii_lowercase())
            };
            key(&a.1).cmp(&key(&b.1))
        });
        for (path, name) in files {
            if name == "base.apk" {
                bases.push(path);
            } else {
                extras.push(path);
            }
        }
    }
    splits.sort_by(|a, b| {
        let key = |path: &Path| {
            let name = path.file_name().map(|name| name.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            let zh = name.contains("zh") || name.contains("hans") || name.contains("hant");
            let config = name.contains("config");
            (u8::from(!zh), u8::from(!config), name)
        };
        key(a).cmp(&key(b))
    });
    let mut all = Vec::new();
    for path in bases.into_iter().chain(extras).chain(splits) {
        if all.len() >= MAX_APKS {
            break;
        }
        if !all.contains(&path) {
            all.push(path);
        }
    }
    all
}

/// The APK files in `root`: the file itself where it is an APK, or the
/// top-level APK files of the folder. Symlinks are not followed.
fn apk_files(root: &Path) -> Vec<(PathBuf, String)> {
    let mut files = Vec::new();
    let Ok(meta) = fs::symlink_metadata(root) else { return files };
    if meta.file_type().is_symlink() {
        return files;
    }
    if meta.is_file() {
        if let Some(name) = root.file_name().and_then(|name| name.to_str()).map(str::to_ascii_lowercase)
            && is_apk(&name)
        {
            files.push((root.to_path_buf(), name));
        }
        return files;
    }
    if !meta.is_dir() {
        return files;
    }
    let Ok(entries) = fs::read_dir(root) else { return files };
    for entry in entries.flatten().take(512) {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else { continue };
        if meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if is_apk(&name) {
            files.push((path, name));
        }
    }
    files
}

fn is_apk(name: &str) -> bool {
    name.len() > 4 && name.ends_with(".apk")
}

/// Whether an APK's name says it is a Chinese split, which may carry the
/// label's Chinese configuration where the base holds the default one.
fn zh_hint(apk: &Path) -> bool {
    let name = apk.file_name().map(|name| name.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    name.contains("zh") || name.contains("hans") || name.contains("hant")
}

/// The manifest's `android:label`, as a literal or a resource id.
fn manifest_spec(apk: &Path) -> Option<LabelSpec> {
    let mut zip = open(apk)?;
    let manifest = entry(&mut zip, "AndroidManifest.xml", MAX_MANIFEST)?;
    manifest_label(&manifest)
}

/// The APK's `resources.arsc`, bounded.
fn read_table(apk: &Path) -> Option<Vec<u8>> {
    let mut zip = open(apk)?;
    entry(&mut zip, "resources.arsc", MAX_TABLE)
}

fn open(apk: &Path) -> Option<ZipArchive<File>> {
    let file = File::open(apk).ok()?;
    ZipArchive::new(file).ok()
}

/// One entry of the zip, read whole, no larger than `limit` bytes
/// decompressed. A size the directory claims is not trusted: reading stops
/// one byte past the limit.
fn entry(zip: &mut ZipArchive<File>, name: &str, limit: u64) -> Option<Vec<u8>> {
    let file = zip.by_name(name).ok()?;
    if file.size() > limit {
        return None;
    }
    let mut data = Vec::with_capacity((file.size() as usize).min(1 << 20));
    let mut limited = file.take(limit.checked_add(1)?);
    limited.read_to_end(&mut data).ok()?;
    if data.len() as u64 > limit {
        return None;
    }
    Some(data)
}

/// A chunk header, checked to lie within `data`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Chunk {
    typ: u16,
    header: usize,
    size: usize,
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    let bytes = data.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn i32_at(data: &[u8], at: usize) -> Option<i32> {
    u32_at(data, at).map(|value| value as i32)
}

fn chunk_at(data: &[u8], at: usize) -> Option<Chunk> {
    let typ = u16_at(data, at)?;
    let header = usize::from(u16_at(data, at + 2)?);
    let size = usize::try_from(u32_at(data, at + 4)?).ok()?;
    if header < 8 || size < header {
        return None;
    }
    if at.checked_add(size)? > data.len() {
        return None;
    }
    Some(Chunk { typ, header, size })
}

/// A `ResStringPool`: the string data of a manifest or resource table, read
/// on demand so a pool with many strings costs only the ones asked for.
struct StringPool<'a> {
    data: &'a [u8],
    base: usize,
    header: usize,
    size: usize,
    count: usize,
    utf8: bool,
    strings_start: usize,
}

impl<'a> StringPool<'a> {
    fn parse(data: &'a [u8], base: usize) -> Option<Self> {
        let chunk = chunk_at(data, base)?;
        if chunk.typ != 0x0001 || chunk.header < 28 {
            return None;
        }
        let count = usize::try_from(u32_at(data, base + 8)?).ok()?;
        let flags = u32_at(data, base + 16)?;
        let strings_start = usize::try_from(u32_at(data, base + 20)?).ok()?;
        let chunk_end = base.checked_add(chunk.size)?;
        let offsets = base.checked_add(chunk.header)?;
        if offsets.checked_add(count.checked_mul(4)?)? > chunk_end {
            return None;
        }
        let strings = base.checked_add(strings_start)?;
        if strings > chunk_end {
            return None;
        }
        Some(StringPool { data, base, header: chunk.header, size: chunk.size, count, utf8: flags & 0x0100 != 0, strings_start })
    }

    /// String `index` of the pool, or `None` where the index or the string
    /// does not read whole within the pool.
    fn get(&self, index: usize) -> Option<String> {
        if index >= self.count {
            return None;
        }
        let offset = usize::try_from(u32_at(self.data, self.base + self.header + index * 4)?).ok()?;
        let chunk_end = self.base.checked_add(self.size)?;
        let at = self.base.checked_add(self.strings_start)?.checked_add(offset)?;
        if at >= chunk_end {
            return None;
        }
        if self.utf8 {
            let (_, after_len) = length8(self.data, at, chunk_end)?;
            let (bytes, after_bytes) = length8(self.data, after_len, chunk_end)?;
            if bytes > MAX_STRING_BYTES {
                return None;
            }
            let end = after_bytes.checked_add(bytes)?;
            if end > chunk_end {
                return None;
            }
            let text = std::str::from_utf8(self.data.get(after_bytes..end)?).ok()?;
            Some(text.to_string())
        } else {
            let (units, after_len) = length16(self.data, at, chunk_end)?;
            if units > MAX_STRING_UNITS {
                return None;
            }
            let end = after_len.checked_add(units.checked_mul(2)?)?;
            if end > chunk_end {
                return None;
            }
            let bytes = self.data.get(after_len..end)?;
            let decoded = char::decode_utf16(bytes.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]]))).collect::<Result<String, _>>().ok()?;
            Some(decoded)
        }
    }
}

/// The two lengths in front of a UTF-8 pool string: its length in UTF-16
/// code units and its length in bytes, each one or two bytes.
fn length8(data: &[u8], at: usize, end: usize) -> Option<(usize, usize)> {
    let first = *data.get(at).filter(|_| at < end)?;
    if first & 0x80 == 0 {
        return Some((usize::from(first), at.checked_add(1)?));
    }
    let second = *data.get(at.checked_add(1)?).filter(|_| at + 1 < end)?;
    Some(((usize::from(first & 0x7f) << 8) | usize::from(second), at.checked_add(2)?))
}

/// The length in front of a UTF-16 pool string, in code units, one or two
/// 16-bit words.
fn length16(data: &[u8], at: usize, end: usize) -> Option<(usize, usize)> {
    if at.checked_add(2)? > end {
        return None;
    }
    let first = u16_at(data, at)?;
    if first & 0x8000 == 0 {
        return Some((usize::from(first), at.checked_add(2)?));
    }
    if at.checked_add(4)? > end {
        return None;
    }
    let second = u16_at(data, at.checked_add(2)?)?;
    Some(((usize::from(first & 0x7fff) << 16) | usize::from(second), at.checked_add(4)?))
}

/// The label of the manifest's `<application>`, read from the binary XML.
fn manifest_label(manifest: &[u8]) -> Option<LabelSpec> {
    let file = chunk_at(manifest, 0)?;
    if file.typ != 0x0003 || file.header < 8 {
        return None;
    }
    let end = file.size;
    let mut pool: Option<StringPool> = None;
    let mut resmap: &[u8] = &[];
    let mut at = file.header;
    let mut seen = 0usize;
    while at + 8 <= end {
        seen += 1;
        if seen > MAX_CHUNKS {
            return None;
        }
        let chunk = chunk_at(manifest, at)?;
        if at.checked_add(chunk.size)? > end {
            return None;
        }
        match chunk.typ {
            0x0001 => {
                if pool.is_none() {
                    pool = StringPool::parse(manifest, at);
                }
            }
            0x0180 => resmap = manifest.get(at + chunk.header..at + chunk.size)?,
            // The first start element called `application` carries the label.
            0x0102 => {
                if let Some(pool) = &pool
                    && let Some(spec) = application_label(manifest, at, chunk, pool, resmap)
                {
                    return Some(spec);
                }
            }
            _ => {}
        }
        at = at.checked_add(chunk.size)?;
    }
    None
}

/// The label attribute of the `<application>` start element at `at`, where it
/// is one; `None` for any other element or where it names nothing.
fn application_label(manifest: &[u8], at: usize, chunk: Chunk, pool: &StringPool, resmap: &[u8]) -> Option<LabelSpec> {
    if chunk.header < 16 {
        return None;
    }
    let ext = at.checked_add(chunk.header)?;
    let chunk_end = at.checked_add(chunk.size)?;
    if ext.checked_add(20)? > chunk_end {
        return None;
    }
    let name = i32_at(manifest, ext + 4)?;
    if name < 0 || pool.get(name as usize)? != "application" {
        return None;
    }
    let attr_start = usize::from(u16_at(manifest, ext + 8)?);
    let attr_size = usize::from(u16_at(manifest, ext + 10)?);
    let attr_count = usize::from(u16_at(manifest, ext + 12)?);
    if attr_size < 20 || attr_count > 4096 {
        return None;
    }
    let first = ext.checked_add(attr_start)?;
    let attrs_end = first.checked_add(attr_count.checked_mul(attr_size)?)?;
    if attr_start < 20 || attrs_end > chunk_end {
        return None;
    }
    let mut fallback = None;
    for k in 0..attr_count {
        let attr = first + k * attr_size;
        let ns = i32_at(manifest, attr)?;
        let attr_name = i32_at(manifest, attr + 4)?;
        if attr_name < 0 {
            continue;
        }
        let attr_name = attr_name as usize;
        let name = pool.get(attr_name)?;
        let mapped = resmap.get(attr_name.checked_mul(4)?..attr_name.checked_mul(4)?.checked_add(4)?);
        let by_id = mapped.is_some_and(|bytes| u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) == ANDROID_LABEL_ID);
        let named = name == "label";
        if !named && !by_id {
            continue;
        }
        let android_ns = ns < 0 || pool.get(ns as usize).is_some_and(|ns| ns.is_empty() || ns == ANDROID_NS);
        let raw = i32_at(manifest, attr + 8)?;
        let data_type = *manifest.get(attr + 15)?;
        let data = u32_at(manifest, attr + 16)?;
        let Some(spec) = label_value(pool, raw, data_type, data) else { continue };
        if (named && android_ns) || by_id {
            return Some(spec);
        }
        if fallback.is_none() {
            fallback = Some(spec);
        }
    }
    fallback
}

/// The attribute's value as a label: a reference id, or the literal string.
fn label_value(pool: &StringPool, raw: i32, data_type: u8, data: u32) -> Option<LabelSpec> {
    match data_type {
        // TYPE_REFERENCE and TYPE_DYNAMIC_REFERENCE.
        0x01 | 0x07 => (data != 0).then_some(LabelSpec::Reference(data)),
        // TYPE_STRING: an index into the manifest's own string pool.
        0x03 => pool
            .get(data as usize)
            .filter(|text| !text.is_empty())
            .map(LabelSpec::Literal)
            .or_else(|| literal_raw(pool, raw)),
        // Anything else: an untyped manifest may still carry the literal in
        // its raw value.
        _ => literal_raw(pool, raw),
    }
}

fn literal_raw(pool: &StringPool, raw: i32) -> Option<LabelSpec> {
    if raw < 0 {
        return None;
    }
    let text = pool.get(raw as usize)?;
    (!text.is_empty() && !text.starts_with('@')).then_some(LabelSpec::Literal(text))
}

/// What a resource lookup settled on: its configuration's rank, and the
/// label text.
type Found = (u8, String);

/// The best label for `rid` in one resource table, following references.
fn resolve_table(table: &[u8], rid: u32) -> Option<Found> {
    let table = Table::parse(table)?;
    let mut seen = BTreeSet::new();
    resolve_rid(&table, rid, 0, &mut seen)
}

fn resolve_rid(table: &Table<'_>, rid: u32, depth: usize, seen: &mut BTreeSet<u32>) -> Option<Found> {
    if depth > MAX_REFS || !seen.insert(rid) {
        return None;
    }
    let mut best: Option<Found> = None;
    for (rank, data_type, data) in table.lookup(rid) {
        let value = match data_type {
            // TYPE_STRING: an index into the table's global value string pool.
            0x03 => table.string(data as usize).and_then(|text| clean_label(&text).map(|label| (rank, label))),
            // A reference to another resource.
            0x01 | 0x07 if data != 0 => resolve_rid(table, data, depth + 1, seen),
            _ => None,
        };
        if let Some((value_rank, label)) = value
            && best.as_ref().is_none_or(|(best_rank, _)| value_rank < *best_rank)
        {
            best = Some((value_rank, label));
            if value_rank == 0 {
                break;
            }
        }
    }
    seen.remove(&rid);
    best
}

/// A parsed `resources.arsc`: its global value string pool and packages.
struct Table<'a> {
    data: &'a [u8],
    global: StringPool<'a>,
    packages: Vec<PackageRef>,
}

#[derive(Clone, Copy)]
struct PackageRef {
    base: usize,
    header: usize,
    size: usize,
    id: u8,
}

impl<'a> Table<'a> {
    fn parse(data: &'a [u8]) -> Option<Table<'a>> {
        let file = chunk_at(data, 0)?;
        if file.typ != 0x0002 || file.header < 12 {
            return None;
        }
        let end = file.size;
        let mut global = None;
        let mut packages = Vec::new();
        let mut at = file.header;
        let mut seen = 0usize;
        while at + 8 <= end {
            seen += 1;
            if seen > MAX_CHUNKS {
                return None;
            }
            let chunk = chunk_at(data, at)?;
            if at.checked_add(chunk.size)? > end {
                return None;
            }
            match chunk.typ {
                0x0001 => {
                    if global.is_none() {
                        global = StringPool::parse(data, at);
                    }
                }
                0x0200 => {
                    if chunk.header >= 284 {
                        let id = u32_at(data, at + 8)? as u8;
                        packages.push(PackageRef { base: at, header: chunk.header, size: chunk.size, id });
                    }
                }
                _ => {}
            }
            at = at.checked_add(chunk.size)?;
        }
        Some(Table { data, global: global?, packages })
    }

    fn string(&self, index: usize) -> Option<String> {
        self.global.get(index)
    }

    /// Every simple value the table gives `rid` in its configurations, best
    /// configuration first. A resource this table does not define gives none.
    fn lookup(&self, rid: u32) -> Vec<(u8, u8, u32)> {
        let package_id = ((rid >> 24) & 0xff) as u8;
        let type_id = ((rid >> 16) & 0xff) as u8;
        let entry_id = (rid & 0xffff) as usize;
        if package_id == 0 || type_id == 0 {
            return Vec::new();
        }
        let mut found = Vec::new();
        let mut chunks = 0usize;
        for package in &self.packages {
            if package.id != package_id {
                continue;
            }
            let end = package.base.checked_add(package.size).unwrap_or(self.data.len());
            let mut at = package.base + package.header;
            while at + 8 <= end {
                chunks += 1;
                if chunks > MAX_CHUNKS {
                    break;
                }
                let Some(chunk) = chunk_at(self.data, at) else { break };
                if at.checked_add(chunk.size).is_none_or(|chunk_end| chunk_end > end) {
                    break;
                }
                if chunk.typ == 0x0201
                    && let Some(value) = self.lookup_type(at, chunk, type_id, entry_id)
                {
                    found.push(value);
                }
                at = at.checked_add(chunk.size).unwrap_or(end);
            }
        }
        found.sort_by_key(|(rank, _, _)| *rank);
        found
    }

    /// The value one `ResTable_type` chunk gives `entry_id`, with its
    /// configuration's rank.
    fn lookup_type(&self, at: usize, chunk: Chunk, type_id: u8, entry_id: usize) -> Option<(u8, u8, u32)> {
        let data = self.data;
        let chunk_end = at.checked_add(chunk.size)?;
        if chunk.header < 24 || *data.get(at + 8)? != type_id {
            return None;
        }
        let flags = *data.get(at + 9)?;
        let entry_count = usize::try_from(u32_at(data, at + 12)?).ok()?;
        let entries_start = usize::try_from(u32_at(data, at + 16)?).ok()?;
        let config_at = at.checked_add(20)?;
        let config_size = usize::try_from(u32_at(data, config_at)?).ok()?;
        if config_size < 4 || 20usize.checked_add(config_size)? > chunk.header {
            return None;
        }
        let rank = locale_rank(data, config_at, config_size);
        let offsets = at.checked_add(chunk.header)?;
        let entries = at.checked_add(entries_start)?;
        if entries > chunk_end {
            return None;
        }
        let offset = if flags & 0x01 != 0 {
            // Sparse: sorted (entry id, offset / 4) pairs; binary search.
            if offsets.checked_add(entry_count.checked_mul(4)?)? > chunk_end {
                return None;
            }
            let (mut low, mut high) = (0usize, entry_count);
            let mut found = None;
            while low < high {
                let mid = low + (high - low) / 2;
                let pair = offsets + mid * 4;
                let index = usize::from(u16_at(data, pair)?);
                if index == entry_id {
                    let units = usize::from(u16_at(data, pair + 2)?);
                    found = Some(units.checked_mul(4)?);
                    break;
                }
                if index < entry_id {
                    low = mid + 1;
                } else {
                    high = mid;
                }
            }
            found?
        } else if flags & 0x02 != 0 {
            // 16-bit offsets in 4-byte units; 0xffff is no entry.
            if offsets.checked_add(entry_count.checked_mul(2)?)? > chunk_end || entry_id >= entry_count {
                return None;
            }
            let off = usize::from(u16_at(data, offsets + entry_id * 2)?);
            if off == 0xffff {
                return None;
            }
            off.checked_mul(4)?
        } else {
            // 32-bit offsets in bytes; 0xffffffff is no entry.
            if offsets.checked_add(entry_count.checked_mul(4)?)? > chunk_end || entry_id >= entry_count {
                return None;
            }
            let off = u32_at(data, offsets + entry_id * 4)?;
            if off == 0xffff_ffff {
                return None;
            }
            usize::try_from(off).ok()?
        };
        let entry = entries.checked_add(offset)?;
        if entry.checked_add(8)? > chunk_end {
            return None;
        }
        let first = u16_at(data, entry)?;
        let entry_flags = u16_at(data, entry + 2)?;
        let word = u32_at(data, entry + 4)?;
        // A compact entry: key in `first`, the data type in the high byte of
        // the flags and the data in `word`.
        if entry_flags & 0x0008 != 0 {
            return Some((rank, (entry_flags >> 8) as u8, word));
        }
        // A complex entry is a bag, not a string.
        if entry_flags & 0x0001 != 0 {
            return None;
        }
        // A full entry: its size, then a Res_value at that offset.
        let size = usize::from(first);
        if size < 8 {
            return None;
        }
        let value = entry.checked_add(size)?;
        if value.checked_add(8)? > chunk_end {
            return None;
        }
        let value_size = usize::from(u16_at(data, value)?);
        if value_size < 8 {
            return None;
        }
        let data_type = *data.get(value + 3)?;
        let value_data = u32_at(data, value + 4)?;
        Some((rank, data_type, value_data))
    }
}

/// How well a configuration suits the user the recovery serves: Chinese
/// (mainland or simplified script) first, then the default configuration,
/// then any other Chinese, then any other configuration.
fn locale_rank(data: &[u8], at: usize, size: usize) -> u8 {
    let language_bytes = config_field(data, at, size, 8, 2);
    if language_bytes.iter().all(|&byte| byte == 0) {
        return 1;
    }
    let language = tag(language_bytes);
    if language != "zh" {
        return 3;
    }
    let country = tag(config_field(data, at, size, 10, 2)).to_ascii_uppercase();
    let script = tag(config_field(data, at, size, 36, 4));
    if script == "Hant" || matches!(country.as_str(), "TW" | "HK" | "MO") {
        2
    } else if script == "Hans" || matches!(country.as_str(), "CN" | "SG") || (country.is_empty() && script.is_empty()) {
        0
    } else {
        2
    }
}

fn config_field<'a>(data: &'a [u8], at: usize, size: usize, offset: usize, len: usize) -> &'a [u8] {
    if size >= offset + len {
        data.get(at + offset..at + offset + len).unwrap_or(&[])
    } else {
        &[]
    }
}

/// A two- or four-byte locale tag as ASCII, cut at its zero terminator; an
/// empty string where the bytes are not one.
fn tag(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&byte| byte == 0).unwrap_or(bytes.len());
    let body = &bytes[..end];
    if body.iter().all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_' || *byte == b'-') {
        String::from_utf8_lossy(body).into_owned()
    } else {
        String::new()
    }
}

/// A label as it is shown: trimmed, its runs of whitespace one space each,
/// control characters turned away, and cut at [`MAX_LABEL_CHARS`] with an
/// ellipsis. Empty labels name nothing.
fn clean_label(raw: &str) -> Option<String> {
    let mut out = String::new();
    let mut space = false;
    let mut count = 0usize;
    let mut cut = false;
    for ch in raw.chars() {
        if ch.is_whitespace() {
            space = !out.is_empty();
            continue;
        }
        if ch.is_control() {
            return None;
        }
        if space {
            out.push(' ');
            space = false;
            count += 1;
        }
        if count >= MAX_LABEL_CHARS {
            cut = true;
            break;
        }
        out.push(ch);
        count += 1;
    }
    if out.is_empty() {
        return None;
    }
    if cut {
        out.push('…');
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    // --- Minimal binary AXML and resources.arsc, written for the tests ---

    fn chunk_header(typ: u16, header: usize, size: usize) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&typ.to_le_bytes());
        out.extend_from_slice(&(header as u16).to_le_bytes());
        out.extend_from_slice(&(size as u32).to_le_bytes());
        out
    }

    fn push_len8(out: &mut Vec<u8>, len: usize) {
        if len < 0x80 {
            out.push(len as u8);
        } else {
            out.push(((len >> 8) as u8) | 0x80);
            out.push(len as u8);
        }
    }

    fn push_len16(out: &mut Vec<u8>, len: usize) {
        if len < 0x8000 {
            out.extend_from_slice(&(len as u16).to_le_bytes());
        } else {
            out.extend_from_slice(&(((len >> 16) as u16) | 0x8000).to_le_bytes());
            out.extend_from_slice(&(len as u16).to_le_bytes());
        }
    }

    /// A `ResStringPool` chunk, UTF-8 or UTF-16.
    fn pool(strings: &[&str], utf8: bool) -> Vec<u8> {
        let mut data = Vec::new();
        let mut offsets = Vec::new();
        for text in strings {
            offsets.push(data.len() as u32);
            if utf8 {
                push_len8(&mut data, text.encode_utf16().count());
                push_len8(&mut data, text.len());
                data.extend_from_slice(text.as_bytes());
                data.push(0);
            } else {
                let units: Vec<u16> = text.encode_utf16().collect();
                push_len16(&mut data, units.len());
                for unit in units {
                    data.extend_from_slice(&unit.to_le_bytes());
                }
                data.extend_from_slice(&0u16.to_le_bytes());
            }
        }
        let strings_start = 28 + offsets.len() * 4;
        while (strings_start + data.len()) % 4 != 0 {
            data.push(0);
        }
        let size = strings_start + data.len();
        let mut out = chunk_header(0x0001, 28, size);
        out.extend_from_slice(&(strings.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(if utf8 { 0x0100u32 } else { 0 }).to_le_bytes());
        out.extend_from_slice(&(strings_start as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        for offset in offsets {
            out.extend_from_slice(&offset.to_le_bytes());
        }
        out.extend_from_slice(&data);
        out
    }

    #[derive(Clone, Copy)]
    enum ManifestLabel<'a> {
        None,
        Literal(&'a str),
        Reference(u32),
    }

    /// A binary `AndroidManifest.xml` with one `<application>` element.
    fn manifest(label: ManifestLabel, utf8: bool, resmap: bool) -> Vec<u8> {
        let mut strings: Vec<&str> = vec!["label", "application", ANDROID_NS];
        let literal = match label {
            ManifestLabel::Literal(text) => {
                strings.push(text);
                Some(strings.len() - 1)
            }
            _ => None,
        };
        let pool = pool(&strings, utf8);
        let mut resmap_chunk = Vec::new();
        if resmap {
            resmap_chunk = chunk_header(0x0180, 8, 12);
            resmap_chunk.extend_from_slice(&ANDROID_LABEL_ID.to_le_bytes());
        }
        let attr = match label {
            ManifestLabel::None => None,
            ManifestLabel::Literal(_) => Some((0x03u8, literal.unwrap() as u32, literal.unwrap() as i32)),
            ManifestLabel::Reference(id) => Some((0x01u8, id, -1)),
        };
        let count = u16::from(attr.is_some());
        let chunk_size = 16 + 20 + usize::from(count) * 20;
        let mut element = chunk_header(0x0102, 16, chunk_size);
        element.extend_from_slice(&0u32.to_le_bytes()); // line
        element.extend_from_slice(&0xffff_ffffu32.to_le_bytes()); // comment
        element.extend_from_slice(&0xffff_ffffu32.to_le_bytes()); // namespace
        element.extend_from_slice(&1u32.to_le_bytes()); // name: application
        element.extend_from_slice(&20u16.to_le_bytes()); // attributeStart
        element.extend_from_slice(&20u16.to_le_bytes()); // attributeSize
        element.extend_from_slice(&count.to_le_bytes());
        element.extend_from_slice(&0u16.to_le_bytes());
        element.extend_from_slice(&0u16.to_le_bytes());
        element.extend_from_slice(&0u16.to_le_bytes());
        if let Some((data_type, data, raw)) = attr {
            element.extend_from_slice(&2u32.to_le_bytes()); // android namespace
            element.extend_from_slice(&0u32.to_le_bytes()); // label
            element.extend_from_slice(&(raw as u32).to_le_bytes());
            element.extend_from_slice(&8u16.to_le_bytes()); // value size
            element.push(0);
            element.push(data_type);
            element.extend_from_slice(&data.to_le_bytes());
        }
        let size = 8 + pool.len() + resmap_chunk.len() + element.len();
        let mut out = chunk_header(0x0003, 8, size);
        out.extend_from_slice(&pool);
        out.extend_from_slice(&resmap_chunk);
        out.extend_from_slice(&element);
        out
    }

    fn config(language: &str, country: &str, script: &str) -> [u8; 64] {
        let mut bytes = [0u8; 64];
        bytes[0..4].copy_from_slice(&64u32.to_le_bytes());
        bytes[8..8 + language.len()].copy_from_slice(language.as_bytes());
        bytes[10..10 + country.len()].copy_from_slice(country.as_bytes());
        bytes[36..36 + script.len()].copy_from_slice(script.as_bytes());
        bytes
    }

    #[derive(Clone, Copy)]
    enum Value {
        Full(u8, u32),
        Compact(u8, u32),
        Complex,
        Missing,
    }

    fn encode(value: Value) -> Vec<u8> {
        match value {
            Value::Full(data_type, data) => {
                let mut out = Vec::new();
                out.extend_from_slice(&8u16.to_le_bytes()); // entry size
                out.extend_from_slice(&0u16.to_le_bytes()); // flags
                out.extend_from_slice(&0u32.to_le_bytes()); // key
                out.extend_from_slice(&8u16.to_le_bytes()); // value size
                out.push(0);
                out.push(data_type);
                out.extend_from_slice(&data.to_le_bytes());
                out
            }
            Value::Compact(data_type, data) => {
                let mut out = Vec::new();
                out.extend_from_slice(&0u16.to_le_bytes()); // key
                out.extend_from_slice(&(((data_type as u16) << 8) | 0x0008).to_le_bytes());
                out.extend_from_slice(&data.to_le_bytes());
                out
            }
            Value::Complex => {
                let mut out = Vec::new();
                out.extend_from_slice(&16u16.to_le_bytes());
                out.extend_from_slice(&1u16.to_le_bytes());
                out.extend_from_slice(&0u32.to_le_bytes());
                out.extend_from_slice(&0u32.to_le_bytes());
                out.extend_from_slice(&0u32.to_le_bytes());
                out
            }
            Value::Missing => Vec::new(),
        }
    }

    /// A `ResTable_type` chunk for `entries`, with the given flags: 0 dense
    /// 32-bit offsets, 0x02 16-bit offsets, 0x01 sparse pairs.
    fn type_chunk(type_id: u8, flags: u8, config: [u8; 64], entries: &[Value]) -> Vec<u8> {
        let header_size = 20 + 64;
        let mut data = Vec::new();
        let mut offsets: Vec<(usize, usize)> = Vec::new(); // (entry id, data offset)
        for (index, value) in entries.iter().enumerate() {
            if matches!(value, Value::Missing) {
                continue;
            }
            offsets.push((index, data.len()));
            data.extend_from_slice(&encode(*value));
        }
        let mut offset_bytes = Vec::new();
        let count = if flags & 0x01 != 0 {
            for (index, offset) in &offsets {
                offset_bytes.extend_from_slice(&(*index as u16).to_le_bytes());
                offset_bytes.extend_from_slice(&((*offset / 4) as u16).to_le_bytes());
            }
            offsets.len()
        } else if flags & 0x02 != 0 {
            let mut by_id: Vec<Option<usize>> = vec![None; entries.len()];
            for (index, offset) in &offsets {
                by_id[*index] = Some(*offset);
            }
            for offset in by_id {
                offset_bytes.extend_from_slice(&offset.map_or(0xffffu16, |offset| (offset / 4) as u16).to_le_bytes());
            }
            entries.len()
        } else {
            let mut by_id: Vec<Option<usize>> = vec![None; entries.len()];
            for (index, offset) in &offsets {
                by_id[*index] = Some(*offset);
            }
            for offset in by_id {
                offset_bytes.extend_from_slice(&offset.map_or(0xffff_ffffu32, |offset| offset as u32).to_le_bytes());
            }
            entries.len()
        };
        let entries_start = (header_size + offset_bytes.len() + 3) & !3;
        let mut chunk = chunk_header(0x0201, header_size, entries_start + data.len());
        chunk.push(type_id);
        chunk.push(flags);
        chunk.extend_from_slice(&0u16.to_le_bytes());
        chunk.extend_from_slice(&(count as u32).to_le_bytes());
        chunk.extend_from_slice(&(entries_start as u32).to_le_bytes());
        chunk.extend_from_slice(&config);
        chunk.extend_from_slice(&offset_bytes);
        chunk.resize(entries_start, 0);
        chunk.extend_from_slice(&data);
        chunk
    }

    fn package(id: u8, chunks: &[Vec<u8>]) -> Vec<u8> {
        let header = 288usize;
        let size = header + chunks.iter().map(Vec::len).sum::<usize>();
        let mut out = chunk_header(0x0200, header, size);
        out.extend_from_slice(&(id as u32).to_le_bytes());
        out.extend_from_slice(&[0u8; 256]); // name
        out.extend_from_slice(&0u32.to_le_bytes()); // typeStrings
        out.extend_from_slice(&0u32.to_le_bytes()); // lastPublicType
        out.extend_from_slice(&0u32.to_le_bytes()); // keyStrings
        out.extend_from_slice(&0u32.to_le_bytes()); // lastPublicKey
        out.extend_from_slice(&0u32.to_le_bytes()); // typeIdOffset
        out.resize(header, 0);
        for chunk in chunks {
            out.extend_from_slice(chunk);
        }
        out
    }

    fn table(strings: &[&str], packages: &[Vec<u8>]) -> Vec<u8> {
        let pool = pool(strings, true);
        let size = 12 + pool.len() + packages.iter().map(Vec::len).sum::<usize>();
        let mut out = chunk_header(0x0002, 12, size);
        out.extend_from_slice(&(packages.len() as u32).to_le_bytes());
        out.extend_from_slice(&pool);
        for package in packages {
            out.extend_from_slice(package);
        }
        out
    }

    fn rid(type_id: u8, entry: u16) -> u32 {
        0x7f00_0000 | (u32::from(type_id) << 16) | u32::from(entry)
    }

    /// A one-package table with a single type's chunks.
    fn one_table(strings: &[&str], type_id: u8, chunks: &[(u8, [u8; 64], Vec<Value>)]) -> Vec<u8> {
        let built: Vec<Vec<u8>> = chunks.iter().map(|(flags, config, entries)| {
            // The flags in the tuple are the offsets kind; sparse also keys on
            // the entry ids, so a caller asks for it by its 0x01 bit.
            type_chunk(type_id, *flags, *config, entries)
        }).collect();
        table(strings, &[package(0x7f, &built)])
    }

    fn apk_bytes(manifest: &[u8], arsc: Option<&[u8]>) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zip.start_file("AndroidManifest.xml", options).unwrap();
        zip.write_all(manifest).unwrap();
        if let Some(arsc) = arsc {
            // resources.arsc is stored by real APKs the platform installs;
            // reading must work for both stored and deflated entries.
            let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
            zip.start_file("resources.arsc", options).unwrap();
            zip.write_all(arsc).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn write_apk(dir: &Path, name: &str, manifest: &[u8], arsc: Option<&[u8]>) -> PathBuf {
        let path = dir.join(name);
        fs::create_dir_all(dir).unwrap();
        fs::write(&path, apk_bytes(manifest, arsc)).unwrap();
        path
    }

    // --- Reading manifests and resource tables ---

    #[test]
    fn a_manifest_literal_names_the_app_with_utf8_and_utf16_pools() {
        for utf8 in [true, false] {
            let bytes = manifest(ManifestLabel::Literal("  Weather  App "), utf8, true);
            assert_eq!(manifest_label(&bytes), Some(LabelSpec::Literal("  Weather  App ".into())), "utf8 {utf8}");
        }
        // Without the resource map, the namespace and name still find it.
        let bytes = manifest(ManifestLabel::Literal("Clock"), false, false);
        assert_eq!(manifest_label(&bytes), Some(LabelSpec::Literal("Clock".into())));
        // A manifest without a label names nothing.
        assert_eq!(manifest_label(&manifest(ManifestLabel::None, false, true)), None);
    }

    #[test]
    fn a_manifest_resource_reference_is_read_from_its_resource_map_and_attribute() {
        let bytes = manifest(ManifestLabel::Reference(rid(9, 1)), false, true);
        assert_eq!(manifest_label(&bytes), Some(LabelSpec::Reference(rid(9, 1))));
        // Without the map, the android namespace on the label attribute does.
        let bytes = manifest(ManifestLabel::Reference(rid(10, 2)), true, false);
        assert_eq!(manifest_label(&bytes), Some(LabelSpec::Reference(rid(10, 2))));
    }

    #[test]
    fn malformed_manifests_name_nothing_and_do_not_panic() {
        assert_eq!(manifest_label(&[]), None);
        assert_eq!(manifest_label(&[0x03, 0x00, 0x08, 0x00]), None);
        let full = manifest(ManifestLabel::Literal("App"), false, true);
        for cut in [1, 7, 12, 20, full.len() / 2, full.len() - 1] {
            assert_eq!(manifest_label(&full[..cut]), None, "cut at {cut}");
        }
        // A chunk whose size runs past the file, and an empty start element.
        let mut bad = full.clone();
        let at = 8 + pool(&["label", "application", ANDROID_NS, "App"], false).len();
        bad[at..].fill(0xff);
        assert_eq!(manifest_label(&bad), None);
    }

    #[test]
    fn a_resource_is_resolved_from_the_chinese_configuration_before_the_default_one() {
        let strings = ["Default", "中文", "繁體", "English"];
        let table = one_table(
            &strings,
            9,
            &[
                (0, config("", "", ""), vec![Value::Full(0x03, 0)]),
                (0, config("en", "", ""), vec![Value::Full(0x03, 3)]),
                (0, config("zh", "TW", ""), vec![Value::Full(0x03, 2)]),
                (0, config("zh", "CN", ""), vec![Value::Full(0x03, 1)]),
            ],
        );
        assert_eq!(resolve_table(&table, rid(9, 0)), Some((0, "中文".to_string())));

        // zh-Hans, carried as the script of the locale, is as good as zh-CN.
        let table = one_table(
            &strings,
            9,
            &[
                (0, config("", "", ""), vec![Value::Full(0x03, 0)]),
                (0, config("zh", "", "Hans"), vec![Value::Full(0x03, 1)]),
            ],
        );
        assert_eq!(resolve_table(&table, rid(9, 0)), Some((0, "中文".to_string())));

        // zh-TW is not the mainland label; the default wins over it.
        let table = one_table(
            &strings,
            9,
            &[
                (0, config("", "", ""), vec![Value::Full(0x03, 0)]),
                (0, config("en", "", ""), vec![Value::Full(0x03, 3)]),
                (0, config("zh", "TW", ""), vec![Value::Full(0x03, 2)]),
            ],
        );
        assert_eq!(resolve_table(&table, rid(9, 0)), Some((1, "Default".to_string())));

        // Where the Chinese configuration has no entry for the resource, the
        // default still names it.
        let table = one_table(
            &strings,
            9,
            &[
                (0, config("zh", "CN", ""), vec![Value::Missing]),
                (0, config("", "", ""), vec![Value::Full(0x03, 0)]),
            ],
        );
        assert_eq!(resolve_table(&table, rid(9, 0)), Some((1, "Default".to_string())));

        // A table with only other languages still gives its name.
        let table = one_table(&strings, 9, &[(0, config("en", "", ""), vec![Value::Full(0x03, 3)])]);
        assert_eq!(resolve_table(&table, rid(9, 0)), Some((3, "English".to_string())));
        // A resource the table does not define names nothing.
        assert_eq!(resolve_table(&table, rid(9, 5)), None);
    }

    #[test]
    fn a_resource_reference_follows_its_chain_and_stops_on_a_cycle() {
        let strings = ["Ref", "Label"];
        // Entry 0 refers to entry 1, which holds the text.
        let table = one_table(
            &strings,
            9,
            &[(
                0,
                config("", "", ""),
                vec![
                    Value::Full(0x01, rid(9, 1)),
                    Value::Full(0x03, 1),
                ],
            )],
        );
        assert_eq!(resolve_table(&table, rid(9, 0)), Some((1, "Label".to_string())));

        // A cycle resolves to nothing rather than spinning.
        let table = one_table(
            &strings,
            9,
            &[(
                0,
                config("", "", ""),
                vec![Value::Full(0x01, rid(9, 1)), Value::Full(0x01, rid(9, 0))],
            )],
        );
        assert_eq!(resolve_table(&table, rid(9, 0)), None);
        // A bag is not a string.
        let table = one_table(&strings, 9, &[(0, config("", "", ""), vec![Value::Complex])]);
        assert_eq!(resolve_table(&table, rid(9, 0)), None);
    }

    #[test]
    fn compact_entries_and_the_16_bit_and_sparse_offset_tables_are_read() {
        let strings = ["Compact", "Offset", "Sparse"];
        // A compact entry: 8 bytes, the data type in the flags' high byte.
        let table = one_table(&strings, 9, &[(0, config("", "", ""), vec![Value::Compact(0x03, 0)])]);
        assert_eq!(resolve_table(&table, rid(9, 0)), Some((1, "Compact".to_string())));

        // 16-bit offsets in 4-byte units, with 0xffff for no entry.
        let table = one_table(
            &strings,
            9,
            &[(
                0x02,
                config("", "", ""),
                vec![Value::Missing, Value::Full(0x03, 1), Value::Compact(0x03, 0)],
            )],
        );
        assert_eq!(resolve_table(&table, rid(9, 1)), Some((1, "Offset".to_string())));
        assert_eq!(resolve_table(&table, rid(9, 2)), Some((1, "Compact".to_string())));
        assert_eq!(resolve_table(&table, rid(9, 0)), None);

        // Sparse pairs: only the entries that exist, sorted by entry id.
        let table = one_table(
            &strings,
            9,
            &[(
                0x01,
                config("zh", "CN", ""),
                vec![Value::Missing, Value::Full(0x03, 2), Value::Missing, Value::Compact(0x03, 0)],
            )],
        );
        assert_eq!(resolve_table(&table, rid(9, 1)), Some((0, "Sparse".to_string())));
        assert_eq!(resolve_table(&table, rid(9, 3)), Some((0, "Compact".to_string())));
        assert_eq!(resolve_table(&table, rid(9, 0)), None);
    }

    #[test]
    fn labels_are_trimmed_and_their_whitespace_runs_become_one_space() {
        assert_eq!(clean_label("  Weather \t App  "), Some("Weather App".into()));
        assert_eq!(clean_label("\n\n"), None);
        assert_eq!(clean_label("Bad\u{7}Name"), None);
        let long = "a".repeat(MAX_LABEL_CHARS + 10);
        let cleaned = clean_label(&long).unwrap();
        assert_eq!(cleaned.chars().count(), MAX_LABEL_CHARS + 1);
        assert!(cleaned.ends_with('…'));
    }

    // --- APK level: base, splits and fallbacks ---

    #[test]
    fn an_apk_literal_label_needs_no_resource_table() {
        let dir = tempfile::tempdir().unwrap();
        write_apk(dir.path(), "base.apk", &manifest(ManifestLabel::Literal("  My  App "), false, true), None);
        assert_eq!(resolve("com.example", &[dir.path().to_path_buf()], &[]), Some("My App".into()));
    }

    #[test]
    fn an_apk_reference_resolves_its_table_with_the_chinese_label_preferred() {
        let dir = tempfile::tempdir().unwrap();
        let strings = ["Default", "中文"];
        let arsc = one_table(
            &strings,
            9,
            &[
                (0, config("", "", ""), vec![Value::Full(0x03, 0)]),
                (0, config("zh", "CN", ""), vec![Value::Full(0x03, 1)]),
            ],
        );
        write_apk(dir.path(), "base.apk", &manifest(ManifestLabel::Reference(rid(9, 0)), false, true), Some(&arsc));
        assert_eq!(resolve("com.example", &[dir.path().to_path_buf()], &[]), Some("中文".into()));
    }

    #[test]
    fn a_split_supplies_the_chinese_label_over_a_default_one_in_the_base() {
        let dir = tempfile::tempdir().unwrap();
        let base = one_table(&["Base App"], 9, &[(0, config("", "", ""), vec![Value::Full(0x03, 0)])]);
        write_apk(dir.path(), "base.apk", &manifest(ManifestLabel::Reference(rid(9, 0)), false, true), Some(&base));
        let split = one_table(&["中文应用"], 9, &[(0, config("zh", "CN", ""), vec![Value::Full(0x03, 0)])]);
        write_apk(dir.path(), "split_config.zh.apk", &manifest(ManifestLabel::None, false, true), Some(&split));
        // An English split is not preferred over the base's default label.
        let english = one_table(&["English App"], 9, &[(0, config("en", "", ""), vec![Value::Full(0x03, 0)])]);
        write_apk(dir.path(), "split_config.en.apk", &manifest(ManifestLabel::None, false, true), Some(&english));
        assert_eq!(resolve("com.example", &[dir.path().to_path_buf()], &[]), Some("中文应用".into()));
    }

    #[test]
    fn a_split_manifest_names_the_app_where_the_base_names_none() {
        let dir = tempfile::tempdir().unwrap();
        write_apk(dir.path(), "base.apk", &manifest(ManifestLabel::None, false, true), None);
        write_apk(dir.path(), "split_config.zh.apk", &manifest(ManifestLabel::Literal("拆分应用"), false, true), None);
        assert_eq!(resolve("com.example", &[dir.path().to_path_buf()], &[]), Some("拆分应用".into()));
    }

    #[test]
    fn a_system_apps_read_only_apk_names_it_too() {
        let dir = tempfile::tempdir().unwrap();
        let system = dir.path().join("system/priv-app/Settings");
        write_apk(&system, "Settings.apk", &manifest(ManifestLabel::Literal("设置"), false, true), None);
        assert_eq!(resolve("com.android.settings", &[], &[system]), Some("设置".into()));
    }

    #[test]
    fn a_bad_apk_or_huge_manifest_falls_back_without_error() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("base.apk"), b"not a zip").unwrap();
        assert_eq!(resolve("com.bad", &[dir.path().to_path_buf()], &[]), None);

        let dir = tempfile::tempdir().unwrap();
        let huge = vec![0u8; MAX_MANIFEST as usize + 1];
        write_apk(dir.path(), "base.apk", &huge, None);
        assert_eq!(resolve("com.huge", &[dir.path().to_path_buf()], &[]), None);
    }

    // --- Scan: names, ordering and system labels ---

    fn layout_at(root: &Path) -> crate::Layout {
        crate::Layout {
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

    fn fresh() -> (tempfile::TempDir, crate::Layout) {
        let tmp = tempfile::tempdir().unwrap();
        let layout = layout_at(tmp.path());
        for dir in [&layout.app_root, &layout.user0, &layout.user_de0] {
            fs::create_dir_all(dir).unwrap();
        }
        fs::create_dir_all(layout.list.parent().unwrap()).unwrap();
        (tmp, layout)
    }

    fn list_line(package: &str, uid: u32, source: &str) -> String {
        format!("{package} {uid} 0 /data/user/0/{package} default 3003 0 1 1 {source}\n")
    }

    #[test]
    fn scan_names_the_apps_orders_them_by_name_and_reads_system_apps_outside_the_app_directory() {
        let (_tmp, layout) = fresh();
        // User apps: package names sort differently from their labels.
        for (package, label) in [("com.a", "beta"), ("com.b", "Alpha"), ("com.c", "alpha")] {
            let dir = layout.app_root.join(format!("~~P==/{package}-AbCdEf12=="));
            write_apk(&dir, "base.apk", &manifest(ManifestLabel::Literal(label), false, true), None);
        }
        // A system app whose code the packages.xml places outside /data/app.
        let system_dir = layout.app_root.parent().unwrap().join("system/priv-app/System");
        write_apk(&system_dir, "System.apk", &manifest(ManifestLabel::Literal("System App"), false, true), None);
        let xml = format!(
            "<?xml version='1.0' encoding='utf-8' standalone='yes' ?>\n<packages>\n\
             <package name=\"com.sys\" codePath=\"{}\" resourcePath=\"{}\" userId=\"1000\" />\n</packages>\n",
            system_dir.display(),
            system_dir.display(),
        );
        fs::write(&layout.xml, xml).unwrap();
        fs::write(
            &layout.list,
            [
                list_line("com.a", 10300, "@null"),
                list_line("com.b", 10301, "com.xiaomi.market"),
                list_line("com.c", 10302, "com.xiaomi.market"),
                list_line("com.sys", 1000, "@null"),
            ]
            .concat(),
        )
        .unwrap();
        let apps = crate::scan(&layout).expect("the apps are read");
        assert_eq!(
            apps.iter().map(|app| app.display_name()).collect::<Vec<_>>(),
            ["Alpha", "alpha", "beta", "System App"],
            "user apps first, each group by display name, package as the tiebreaker"
        );
        assert_eq!(apps.iter().map(|app| app.package.as_str()).collect::<Vec<_>>(), ["com.b", "com.c", "com.a", "com.sys"]);
        assert_eq!(apps[0].label.as_deref(), Some("Alpha"));
        assert_eq!(apps[3].label.as_deref(), Some("System App"));
        assert!(apps[3].system && apps[3].code_dirs.is_empty(), "a system app's label is read outside the app directory");
    }

    #[test]
    fn scan_falls_back_to_the_package_name_where_an_apk_names_none() {
        let (_tmp, layout) = fresh();
        let dir = layout.app_root.join("~~P==/com.plain-AbCdEf12==");
        write_apk(&dir, "base.apk", &manifest(ManifestLabel::None, false, true), None);
        fs::write(&layout.list, list_line("com.plain", 10300, "@null")).unwrap();
        let apps = crate::scan(&layout).expect("the apps are read");
        assert_eq!(apps[0].label, None);
        assert_eq!(apps[0].display_name(), "com.plain");
    }
}
