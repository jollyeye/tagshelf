//! The tag library (library.json): tags, ratings, pinned folders, saved filters, settings.
//! Only files that carry tags or a rating are stored; the file system is the source of truth.
//! The JSON format is identical to the Go version, so libraries move between versions freely.

use crate::ai::vecs;
use crate::util::*;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::time::Duration;

fn nullable<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}
/// A list, also accepting a single string (rules from before "any of" existed).
fn one_or_many<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum M {
        One(String),
        Many(Vec<String>),
        Nothing(()),
    }
    Ok(match M::deserialize(d)? {
        M::One(s) => vec![s],
        M::Many(v) => v,
        M::Nothing(()) => vec![],
    })
}

fn is_zero(n: &i64) -> bool {
    *n == 0
}
fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct FileRec {
    pub id: String,
    pub path: String,
    pub name: String,
    pub dir: String,
    pub ext: String,
    pub kind: String,
    pub size: i64,
    pub mtime: i64,
    pub added: i64,
    #[serde(skip_serializing_if = "Vec::is_empty", deserialize_with = "nullable")]
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "is_zero")]
    pub rating: i64,
    #[serde(skip_serializing_if = "is_false")]
    pub isdir: bool,
    /// content type set by the user: "scene", "story" or "series" ("" = none; images and videos are panels)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub ctype: String,
    /// left out when its scene or story plays
    #[serde(skip_serializing_if = "is_false")]
    pub noplay: bool,
    /// the item's identity on its drive (NTFS file id), to find it again after it was moved outside TagShelf
    #[serde(skip_serializing_if = "String::is_empty")]
    pub fid: String,
    /// a game folder: the program to start, relative to the folder (your choice)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub launch: String,
    #[serde(skip)]
    pub missing: bool,
}

impl FileRec {
    /// Whether the library still needs to remember this file.
    pub fn keep(&self) -> bool {
        !self.tags.is_empty() || self.rating != 0 || !self.ctype.is_empty() || self.noplay
    }
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct TagInfo {
    pub color: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub used: i64,
    /// id of the Shelf category this tag belongs to ("" = uncategorized)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub category: String,
    /// picture chosen for the tag's card and page banner ("" = automatic)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cover: String,
    /// icon (poster / avatar) chosen for the tag; may be a transparent picture
    #[serde(skip_serializing_if = "String::is_empty")]
    pub icon: String,
    /// banner picture chosen for the top of the tag's page
    #[serde(skip_serializing_if = "String::is_empty")]
    pub banner: String,
    /// extra tabs on this tag's Shelf page
    #[serde(skip_serializing_if = "Vec::is_empty", deserialize_with = "nullable")]
    pub tabs: Vec<PageTab>,
}

/// A tab on a tag page that lists tags of one category. Filter: "exclude" = every tag of the
/// category that shares files with the page, except the listed ones; "only" = exactly the listed tags.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct PageTab {
    pub id: String,
    pub label: String,
    pub category: String,
    /// "exclude" (default) or "only"
    pub mode: String,
    #[serde(deserialize_with = "nullable")]
    pub only: Vec<String>,
    #[serde(alias = "hidden", deserialize_with = "nullable")]
    pub exclude: Vec<String>,
    /// a content-type tab instead ("panel", "scene", "story", "series"): lists what carries the page's tag
    #[serde(skip_serializing_if = "String::is_empty")]
    pub ctype: String,
}

/// A Shelf category ("Topics", "Characters", ...) with its layout preset.
#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Category {
    pub id: String,
    pub name: String,
    pub color: String,
    /// banner | profile | gallery | timeline
    pub preset: String,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct View {
    pub id: String,
    pub name: String,
    pub state: Value,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Prefs {
    #[serde(rename = "watchDownloads")]
    pub watch_downloads: bool,
    #[serde(rename = "watchDirs", deserialize_with = "nullable")]
    pub watch_dirs: Vec<String>,
    pub background: bool,
    pub unblock: bool,
    #[serde(rename = "noDriveWatch")]
    pub no_drive_watch: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { watch_downloads: true, watch_dirs: vec![], background: false, unblock: false, no_drive_watch: false }
    }
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Cover {
    pub folder: String,
    pub image: String,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
pub struct TagRule {
    /// any of these tags (OR) - older libraries stored a single tag
    #[serde(deserialize_with = "one_or_many")]
    pub when: Vec<String>,
    #[serde(default)]
    pub add: Vec<String>,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Pair {
    pub from: String,
    pub to: String,
}

#[derive(Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct LibData {
    pub version: i64,
    #[serde(skip_serializing_if = "Vec::is_empty", deserialize_with = "nullable")]
    pub roots: Vec<String>,
    #[serde(deserialize_with = "nullable")]
    pub pins: Vec<String>,
    #[serde(deserialize_with = "nullable")]
    pub files: HashMap<String, FileRec>,
    #[serde(deserialize_with = "nullable")]
    pub tags: HashMap<String, TagInfo>,
    #[serde(deserialize_with = "nullable")]
    pub views: Vec<View>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<Value>,
    pub prefs: Prefs,
    #[serde(rename = "recentDirs", skip_serializing_if = "Vec::is_empty", deserialize_with = "nullable")]
    pub recent: Vec<String>,
    #[serde(skip_serializing_if = "HashMap::is_empty", deserialize_with = "nullable")]
    pub rejected: HashMap<String, Vec<String>>,
    #[serde(skip_serializing_if = "HashMap::is_empty", deserialize_with = "nullable")]
    pub covers: HashMap<String, Cover>,
    #[serde(skip_serializing_if = "Vec::is_empty", deserialize_with = "nullable")]
    pub categories: Vec<Category>,
    /// tag rules: when `when` is added, the `add` tags are added too ("tiger" -> "animals")
    #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "nullable")]
    pub rules: Vec<TagRule>,

    #[serde(skip)]
    pub tag_idx: HashMap<String, String>,
    #[serde(skip)]
    pub rev: u64,
    #[serde(skip)]
    pub orphans: HashMap<String, Vec<String>>,
}

pub struct Library {
    d: RwLock<LibData>,
    path: String,
    saver: Debounce,
}

#[derive(Serialize, Clone, Debug)]
pub struct TagOut {
    pub name: String,
    pub color: String,
    pub count: i64,
    pub used: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub category: String,
}

fn orphan_key(name: &str, size: i64, mtime: i64) -> String {
    format!("{}|{}|{}", lower(name), size, mtime)
}

pub fn rec_from_meta(path: &str, md: &std::fs::Metadata) -> FileRec {
    let ext = lower_ext(path);
    let mut f = FileRec {
        id: file_id(path),
        path: path.to_string(),
        name: base_name(path),
        dir: dir_name(path),
        kind: kind_of(&ext).to_string(),
        ext,
        size: md.len() as i64,
        mtime: mtime_unix(md),
        added: now_unix(),
        isdir: md.is_dir(),
        ..Default::default()
    };
    if f.isdir {
        f.kind = "folder".into();
        f.ext = String::new();
        f.size = 0;
    }
    f
}

impl LibData {
    /// The stored spelling for a tag, creating it if needed.
    /// The tags plus everything the rules add for them (also chains: tiger -> cat -> animals).
    pub fn with_rule_tags(&mut self, tags: Vec<String>) -> Vec<String> {
        if self.rules.is_empty() {
            return tags;
        }
        let mut out = tags;
        let mut i = 0;
        while i < out.len() && out.len() < 200 {
            let cur = lower(&out[i]);
            let extra: Vec<String> = self.rules.iter().filter(|r| r.when.iter().any(|w| lower(w) == cur)).flat_map(|r| r.add.clone()).collect();
            for e in extra {
                let c = self.canon(&e);
                if !c.is_empty() && !out.iter().any(|x| lower(x) == lower(&c)) {
                    out.push(c);
                }
            }
            i += 1;
        }
        out
    }

    pub fn canon(&mut self, name: &str) -> String {
        let name = clean_tag(name);
        if name.is_empty() {
            return name;
        }
        let key = lower(&name);
        if let Some(c) = self.tag_idx.get(&key) {
            return c.clone();
        }
        self.tag_idx.insert(key, name.clone());
        self.tags.insert(name.clone(), TagInfo { color: auto_color(&name), ..Default::default() });
        name
    }

    /// Series folders with exactly the same name (on other drives, say) are one series: these are
    /// the others of `path`'s series (empty when it is not a series folder).
    pub fn series_twins(&self, path: &str) -> Vec<String> {
        let Some(me) = self.files.get(&file_id(path)) else { return vec![] };
        if !(me.isdir && me.ctype == "series") {
            return vec![];
        }
        self.files.values().filter(|f| f.isdir && f.ctype == "series" && !f.missing && f.name == me.name && f.id != me.id).map(|f| f.path.clone()).collect()
    }

    /// The paths plus the twins of any series folder among them (they share their tags).
    pub fn with_twins(&self, paths: &[String]) -> Vec<String> {
        let mut out: Vec<String> = paths.to_vec();
        for p in paths {
            for t in self.series_twins(p) {
                if !out.iter().any(|x| same_path(x, &t)) {
                    out.push(t);
                }
            }
        }
        out
    }

    pub fn ensure(&mut self, path: &str) -> std::io::Result<&mut FileRec> {
        let id = file_id(path);
        if !self.files.contains_key(&id) {
            let md = std::fs::metadata(path)?;
            let mut f = rec_from_meta(path, &md);
            f.fid = crate::platform::file_key(path);
            self.files.insert(id.clone(), f);
        }
        Ok(self.files.get_mut(&id).unwrap())
    }
}

impl Library {
    pub fn load(dir: &str) -> std::io::Result<&'static Library> {
        let path = join(dir, "library.json");
        let mut d = LibData { version: 2, ..Default::default() };
        let mut old_version = 2;
        match std::fs::read(&path) {
            Ok(b) => match serde_json::from_slice::<LibData>(&b) {
                Ok(parsed) => {
                    d = parsed;
                    old_version = d.version;
                    if old_version < 2 {
                        let _ = std::fs::write(join(dir, "library.v1.backup.json"), &b);
                    } else {
                        let _ = std::fs::write(format!("{path}.bak"), &b);
                    }
                }
                Err(e) => {
                    log::warn(&format!("library.json is unreadable ({e}); trying backup"));
                    let stamp = now_unix();
                    let _ = std::fs::rename(&path, format!("{path}.corrupt-{stamp}"));
                    if let Ok(bb) = std::fs::read(format!("{path}.bak")) {
                        if let Ok(parsed) = serde_json::from_slice::<LibData>(&bb) {
                            d = parsed;
                        }
                    }
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let mut migrate = false;
        if old_version < 2 {
            // v1 scanned whole folders; v2 only remembers files with tags or a rating,
            // and the old library folders become pinned folders in the tree.
            let roots = std::mem::take(&mut d.roots);
            d.pins.extend(roots);
            d.files.retain(|_, f| !f.tags.is_empty() || f.rating != 0);
            d.version = 2;
            migrate = true;
        }
        let mut missing_tags = vec![];
        for f in d.files.values_mut() {
            if f.id.is_empty() {
                f.id = file_id(&f.path);
            }
            for t in &f.tags {
                if !d.tags.contains_key(t) {
                    missing_tags.push(t.clone());
                }
            }
        }
        for t in missing_tags {
            let c = auto_color(&t);
            d.tags.entry(t).or_insert(TagInfo { color: c, ..Default::default() });
        }
        // Go stored ids that may differ from the key after a migration; key everything by id.
        let files = std::mem::take(&mut d.files);
        for (_, f) in files {
            d.files.insert(f.id.clone(), f);
        }
        let names: Vec<String> = d.tags.keys().cloned().collect();
        for n in names {
            d.tag_idx.insert(lower(&n), n);
        }
        let lib: &'static Library = Box::leak(Box::new(Library { d: RwLock::new(d), path, saver: Debounce::new(Duration::from_millis(900)) }));
        if migrate {
            let _ = lib.flush();
        }
        Ok(lib)
    }

    pub fn r(&self) -> RwLockReadGuard<'_, LibData> {
        self.d.read().unwrap_or_else(|e| e.into_inner())
    }
    pub fn w(&self) -> RwLockWriteGuard<'_, LibData> {
        self.d.write().unwrap_or_else(|e| e.into_inner())
    }

    pub fn flush(&self) -> std::io::Result<()> {
        let b = {
            let d = self.r();
            serde_json::to_vec(&*d).map_err(std::io::Error::other)?
        };
        let tmp = format!("{}.tmp", self.path);
        std::fs::write(&tmp, b)?;
        std::fs::rename(&tmp, &self.path)
    }

    /// Schedules a save; may be called with or without the lock held.
    pub fn touch(&'static self, d: &mut LibData) {
        d.rev += 1;
        self.saver.schedule(move || {
            if let Err(e) = self.flush() {
                log::warn(&format!("save failed: {e}"));
            }
        });
    }

    pub fn rev(&self) -> u64 {
        self.r().rev
    }

    pub fn lookup(&self, path: &str) -> Option<FileRec> {
        self.r().files.get(&file_id(path)).cloned()
    }

    // ---------- listing support ----------

    /// Fills in tags and ratings for directory entries and re-attaches tags to files that were
    /// moved or renamed outside TagShelf (matched by name, size and modified time).
    pub fn annotate(&'static self, entries: &mut [crate::fsops::Entry]) -> i64 {
        let mut cands = vec![];
        {
            let d = self.r();
            let has_orphans = !d.orphans.is_empty();
            for (i, e) in entries.iter_mut().enumerate() {
                if let Some(f) = d.files.get(&file_id(&e.p)) {
                    e.t = f.tags.clone();
                    e.r = f.rating;
                    e.c = f.ctype.clone();
                    e.np = f.noplay;
                } else if has_orphans && !e.d {
                    cands.push(i);
                }
            }
        }
        if cands.is_empty() {
            return 0;
        }
        let mut relinked = 0;
        let mut d = self.w();
        for i in cands {
            let e = &mut entries[i];
            let k = orphan_key(&e.n, e.s, e.m);
            let Some(ids) = d.orphans.get_mut(&k) else { continue };
            if ids.is_empty() {
                continue;
            }
            let old_id = ids.remove(0);
            if ids.is_empty() {
                d.orphans.remove(&k);
            }
            let Some(mut old) = d.files.remove(&old_id) else { continue };
            old.path = e.p.clone();
            old.name = e.n.clone();
            old.dir = dir_name(&e.p);
            old.id = file_id(&e.p);
            old.missing = false;
            e.t = old.tags.clone();
            e.r = old.rating;
            e.c = old.ctype.clone();
            e.np = old.noplay;
            let nid = old.id.clone();
            d.files.insert(nid.clone(), old);
            relinked += 1;
            vecs().rekey(&[(old_id, nid.clone())].into_iter().collect(), &[(nid, e.p.clone())].into_iter().collect());
        }
        if relinked > 0 {
            self.touch(&mut d);
        }
        relinked
    }

    /// Flags remembered files that no longer exist and indexes them for relinking.
    pub fn check_missing(&self) {
        let snap: Vec<(String, String)> = self.r().files.iter().map(|(id, f)| (id.clone(), f.path.clone())).collect();
        let mut gone = std::collections::HashSet::new();
        for (id, p) in snap {
            if let Err(e) = std::fs::symlink_metadata(&p) {
                if e.kind() == std::io::ErrorKind::NotFound {
                    gone.insert(id);
                }
            }
        }
        let mut d = self.w();
        let mut orphans: HashMap<String, Vec<String>> = HashMap::new();
        for (id, f) in d.files.iter_mut() {
            f.missing = gone.contains(id);
            if f.missing && !f.isdir {
                orphans.entry(orphan_key(&f.name, f.size, f.mtime)).or_default().push(id.clone());
            }
        }
        d.orphans = orphans;
    }

    pub fn missing_list(&self) -> Vec<FileRec> {
        let d = self.r();
        let mut out: Vec<FileRec> = d.files.values().filter(|f| f.missing).cloned().collect();
        out.sort_by(|a, b| natural_cmp(&lower(&a.path), &lower(&b.path)));
        out
    }

    pub fn missing_count(&self) -> usize {
        self.r().files.values().filter(|f| f.missing).count()
    }

    pub fn purge_missing(&'static self, ids: &[String]) -> i64 {
        let mut d = self.w();
        let want: std::collections::HashSet<&String> = ids.iter().collect();
        let before = d.files.len();
        d.files.retain(|id, f| !(f.missing && (want.is_empty() || want.contains(id))));
        let n = (before - d.files.len()) as i64;
        if n > 0 {
            self.touch(&mut d);
        }
        n
    }

    // ---------- moves, copies ----------

    /// Follows files and folders that were moved or renamed through TagShelf.
    pub fn relocate(&'static self, pairs: &[Pair]) {
        if pairs.is_empty() {
            return;
        }
        let mut d = self.w();
        let mut moves: Vec<(String, String)> = vec![]; // old id, new path
        for (id, f) in d.files.iter() {
            for p in pairs {
                if let Some(np) = map_under(&f.path, &p.from, &p.to) {
                    moves.push((id.clone(), np));
                    break;
                }
            }
        }
        let mut id_map = HashMap::new();
        let mut path_map = HashMap::new();
        let mut moved = vec![];
        for (old, np) in &moves {
            if let Some(mut f) = d.files.remove(old) {
                f.path = np.clone();
                f.name = base_name(np);
                f.dir = dir_name(np);
                if !f.isdir {
                    f.ext = lower_ext(np);
                    f.kind = kind_of(&f.ext).to_string();
                }
                f.id = file_id(np);
                f.missing = false;
                let key = crate::platform::file_key(np);
                if !key.is_empty() {
                    f.fid = key;
                }
                moved.push((old.clone(), f));
            }
        }
        for (old, f) in moved {
            id_map.insert(old, f.id.clone());
            path_map.insert(f.id.clone(), f.path.clone());
            d.files.insert(f.id.clone(), f);
        }
        if !moves.is_empty() {
            vecs().rekey(&id_map, &path_map);
            self.touch(&mut d);
        }
        if crate::covers::relocate_covers(&mut d, pairs) {
            self.touch(&mut d);
        }
        // pictures chosen for Shelf tag pages follow too
        let mut cover_moved = false;
        for t in d.tags.values_mut() {
            for pic in [&mut t.cover, &mut t.icon, &mut t.banner] {
                if pic.is_empty() {
                    continue;
                }
                if let Some(np) = pairs.iter().find_map(|p| map_under(pic, &p.from, &p.to)) {
                    *pic = np;
                    cover_moved = true;
                }
            }
        }
        if cover_moved {
            self.touch(&mut d);
        }
        drop(d);
        // fingerprints also exist for untagged files, so follow those too
        vecs().relocate_paths(pairs);
    }

    /// Gives copies the same tags and rating as their originals.
    pub fn copy_meta(&'static self, pairs: &[Pair]) {
        let mut d = self.w();
        let mut n = 0;
        for p in pairs {
            let src = d.files.get(&file_id(&p.from)).cloned();
            vecs().copy(&p.from, &p.to);
            let Some(src) = src else { continue };
            let Ok(md) = std::fs::metadata(&p.to) else { continue };
            let mut nf = rec_from_meta(&p.to, &md);
            nf.fid = crate::platform::file_key(&p.to);
            nf.tags = src.tags.clone();
            nf.rating = src.rating;
            d.files.insert(nf.id.clone(), nf);
            n += 1;
        }
        if n > 0 {
            self.touch(&mut d);
        }
    }

    // ---------- tags & metadata ----------

    pub fn tag_paths(&'static self, paths: &[String], add: &[String], remove: &[String]) -> (HashMap<String, Vec<String>>, Option<ApiErr>) {
        let mut d = self.w();
        let add_c: Vec<String> = add.iter().map(|a| d.canon(a)).filter(|c| !c.is_empty()).collect();
        let add_c = d.with_rule_tags(add_c);
        let rem: std::collections::HashSet<String> =
            remove.iter().filter_map(|r| d.tag_idx.get(&lower(&clean_tag(r))).cloned()).collect();
        let now = now_unix();
        for a in &add_c {
            if let Some(t) = d.tags.get_mut(a) {
                t.used = now;
            }
        }
        let mut out = HashMap::new();
        let mut first_err = None;
        let paths = d.with_twins(paths);
        for p in &paths {
            let id = file_id(p);
            if !d.files.contains_key(&id) {
                if add_c.is_empty() {
                    continue;
                }
                if let Err(e) = d.ensure(p) {
                    first_err.get_or_insert(ApiErr::from(e));
                    continue;
                }
            }
            let f = d.files.get_mut(&id).unwrap();
            let mut nt: Vec<String> = f.tags.iter().filter(|t| !rem.contains(*t)).cloned().collect();
            for a in &add_c {
                if !nt.contains(a) {
                    nt.push(a.clone());
                }
            }
            sort_tags(&mut nt);
            f.tags = nt.clone();
            let drop_it = !f.keep();
            out.insert(p.clone(), nt);
            if drop_it {
                d.files.remove(&id);
            }
        }
        self.touch(&mut d);
        (out, first_err)
    }

    /// Sets exact tag lists (used by undo).
    pub fn set_exact_tags(&'static self, items: &serde_json::Map<String, Value>) -> HashMap<String, Option<Vec<String>>> {
        let mut d = self.w();
        let mut out = HashMap::new();
        // a series' twins get the same tags
        let mut all: Vec<(String, Value)> = items.iter().map(|(p, t)| (p.clone(), t.clone())).collect();
        for (p, t) in items {
            for tw in d.series_twins(p) {
                if !items.keys().any(|k| same_path(k, &tw)) {
                    all.push((tw, t.clone()));
                }
            }
        }
        for (p, tags) in &all {
            let mut nt: Vec<String> = vec![];
            for t in strs_of(Some(tags)) {
                let c = d.canon(&t);
                if !c.is_empty() && !nt.contains(&c) {
                    nt.push(c);
                }
            }
            sort_tags(&mut nt);
            let id = file_id(p);
            if !d.files.contains_key(&id) {
                if nt.is_empty() {
                    out.insert(p.clone(), None);
                    continue;
                }
                if d.ensure(p).is_err() {
                    continue;
                }
            }
            let f = d.files.get_mut(&id).unwrap();
            f.tags = nt.clone();
            let drop_it = !f.keep();
            out.insert(p.clone(), Some(nt));
            if drop_it {
                d.files.remove(&id);
            }
        }
        self.touch(&mut d);
        out
    }

    pub fn set_rating(&'static self, paths: &[String], r: i64) {
        let r = r.clamp(0, 5);
        let mut d = self.w();
        for p in paths {
            let id = file_id(p);
            if !d.files.contains_key(&id) && (r == 0 || d.ensure(p).is_err()) {
                continue;
            }
            let f = d.files.get_mut(&id).unwrap();
            f.rating = r;
            if !f.keep() {
                d.files.remove(&id);
            }
        }
        self.touch(&mut d);
    }

    pub fn create_tag(&'static self, name: &str) -> ApiResult<String> {
        let mut d = self.w();
        let c = d.canon(name);
        if c.is_empty() {
            return bad("tag name is empty");
        }
        self.touch(&mut d);
        Ok(c)
    }

    pub fn rename_tag(&'static self, from: &str, to: &str) -> ApiResult<()> {
        let to = clean_tag(to);
        if to.is_empty() {
            return bad("tag name is empty");
        }
        let mut d = self.w();
        let Some(src) = d.tag_idx.get(&lower(&clean_tag(from))).cloned() else { return bad("no such tag") };
        let existing = d.tag_idx.get(&lower(&to)).cloned();
        let merge = matches!(&existing, Some(e) if lower(e) != lower(&src));
        let dst = if merge { existing.unwrap() } else { to };
        for f in d.files.values_mut() {
            if !f.tags.contains(&src) {
                continue;
            }
            let mut nt: Vec<String> = f.tags.iter().filter(|t| **t != src).cloned().collect();
            if !nt.contains(&dst) {
                nt.push(dst.clone());
            }
            sort_tags(&mut nt);
            f.tags = nt;
        }
        for info in d.tags.values_mut() {
            for tab in info.tabs.iter_mut() {
                for list in [&mut tab.only, &mut tab.exclude] {
                    for h in list.iter_mut() {
                        if *h == src {
                            *h = dst.clone();
                        }
                    }
                    let mut seen = std::collections::HashSet::new();
                    list.retain(|x| seen.insert(x.clone()));
                }
            }
        }
        for rej in d.rejected.values_mut() {
            for t in rej.iter_mut() {
                if *t == src {
                    *t = dst.clone();
                }
            }
        }
        for r in d.rules.iter_mut() {
            for list in [&mut r.when, &mut r.add] {
                for t in list.iter_mut() {
                    if *t == src {
                        *t = dst.clone();
                    }
                }
                let mut seen = std::collections::HashSet::new();
                list.retain(|x| seen.insert(x.clone()));
            }
            let w = r.when.clone();
            r.add.retain(|x| !w.contains(x));
        }
        d.rules.retain(|r| !r.add.is_empty() && !r.when.is_empty());
        let info = d.tags.remove(&src);
        d.tag_idx.remove(&lower(&src));
        if !merge {
            let info = info.unwrap_or_else(|| TagInfo { color: auto_color(&dst), ..Default::default() });
            d.tags.insert(dst.clone(), info);
            d.tag_idx.insert(lower(&dst), dst);
        } else if let (Some(old), Some(t)) = (info, d.tags.get_mut(&dst)) {
            // merging: keep the target's settings, borrow what it doesn't have yet
            if t.category.is_empty() {
                t.category = old.category;
            }
            if t.cover.is_empty() {
                t.cover = old.cover;
            }
            if t.tabs.is_empty() {
                t.tabs = old.tabs;
            }
            if t.icon.is_empty() {
                t.icon = old.icon;
            }
            if t.banner.is_empty() {
                t.banner = old.banner;
            }
        }
        self.touch(&mut d);
        Ok(())
    }

    pub fn delete_tag(&'static self, name: &str) {
        let mut d = self.w();
        let Some(c) = d.tag_idx.get(&lower(&clean_tag(name))).cloned() else { return };
        d.files.retain(|_, f| {
            if f.tags.contains(&c) {
                f.tags.retain(|t| *t != c);
                return f.keep();
            }
            true
        });
        d.tags.remove(&c);
        d.tag_idx.remove(&lower(&c));
        for r in d.rules.iter_mut() {
            r.when.retain(|t| *t != c);
            r.add.retain(|t| *t != c);
        }
        d.rules.retain(|r| !r.add.is_empty() && !r.when.is_empty());
        self.touch(&mut d);
    }

    // ---------- tag rules ----------

    pub fn rules(&self) -> Vec<TagRule> {
        self.r().rules.clone()
    }

    /// Replaces the rules (tag names are cleaned up; new tags are created).
    pub fn set_rules(&'static self, rules: Vec<TagRule>) -> Vec<TagRule> {
        let mut d = self.w();
        let mut out: Vec<TagRule> = vec![];
        let clean = |d: &mut LibData, list: Vec<String>| -> Vec<String> {
            let mut v: Vec<String> = vec![];
            for a in list {
                let c = d.canon(&a);
                if !c.is_empty() && !v.iter().any(|x| lower(x) == lower(&c)) {
                    v.push(c);
                }
            }
            v
        };
        for r in rules {
            let when = clean(&mut d, r.when);
            let add: Vec<String> = clean(&mut d, r.add).into_iter().filter(|a| !when.iter().any(|w| lower(w) == lower(a))).collect();
            if when.is_empty() || add.is_empty() {
                continue;
            }
            out.push(TagRule { when, add });
        }
        d.rules = out.clone();
        self.touch(&mut d);
        out
    }

    /// How many items have any of the rule's first tags (for "Apply to N tagged").
    pub fn rule_counts(&self) -> Vec<i64> {
        let d = self.r();
        d.rules.iter().map(|r| d.files.values().filter(|f| f.tags.iter().any(|t| r.when.contains(t))).count() as i64).collect()
    }

    /// Applies rule number `i` to what already has one of its first tags. Returns how many items changed.
    pub fn apply_rule(&'static self, i: usize) -> usize {
        let mut d = self.w();
        let Some(rule) = d.rules.get(i).cloned() else { return 0 };
        let want = d.with_rule_tags(rule.add.clone());
        let mut n = 0;
        for f in d.files.values_mut() {
            if !f.tags.iter().any(|t| rule.when.contains(t)) {
                continue;
            }
            let before = f.tags.len();
            for t in &want {
                if !f.tags.contains(t) {
                    f.tags.push(t.clone());
                }
            }
            if f.tags.len() != before {
                sort_tags(&mut f.tags);
                n += 1;
            }
        }
        if n > 0 {
            self.touch(&mut d);
        }
        n
    }

    pub fn set_tag_color(&'static self, name: &str, color: &str) {
        let mut d = self.w();
        if let Some(c) = d.tag_idx.get(&lower(&clean_tag(name))).cloned() {
            if color.len() == 7 && color.starts_with('#') {
                if let Some(t) = d.tags.get_mut(&c) {
                    t.color = color.to_string();
                }
                self.touch(&mut d);
            }
        }
    }

    pub fn save_view(&'static self, name: &str, state: Value) {
        let name = name.trim().to_string();
        let mut d = self.w();
        if let Some(v) = d.views.iter_mut().find(|v| lower(&v.name) == lower(&name)) {
            v.state = state;
        } else {
            d.views.push(View { id: rand_hex(4), name, state });
        }
        self.touch(&mut d);
    }

    pub fn delete_view(&'static self, id: &str) {
        let mut d = self.w();
        d.views.retain(|v| v.id != id);
        self.touch(&mut d);
    }

    /// Settings are merged key by key (several windows each send what they own), and saving them does
    /// not count as a library change, so other windows do not reload their files for it.
    pub fn set_settings(&'static self, raw: Value) {
        let mut d = self.w();
        match (d.settings.as_mut(), raw) {
            (Some(Value::Object(old)), Value::Object(new)) => {
                for (k, v) in new {
                    old.insert(k, v);
                }
            }
            (_, raw) => d.settings = Some(raw),
        }
        drop(d);
        self.saver.schedule(move || {
            if let Err(e) = self.flush() {
                log::warn(&format!("save failed: {e}"));
            }
        });
    }

    pub fn set_pin(&'static self, path: &str, on: bool) {
        let mut d = self.w();
        d.pins.retain(|p| !same_path(p, path));
        if on {
            d.pins.push(path.to_string());
        }
        self.touch(&mut d);
    }

    pub fn add_recent_dir(&'static self, p: &str) {
        let mut d = self.w();
        let mut out = vec![p.to_string()];
        for r in &d.recent {
            if !same_path(r, p) && out.len() < 8 {
                out.push(r.clone());
            }
        }
        d.recent = out;
        self.touch(&mut d);
    }

    pub fn reject(&'static self, paths: &[String], tag: &str) {
        let mut d = self.w();
        for p in paths {
            let list = d.rejected.entry(file_id(p)).or_default();
            if !list.iter().any(|t| t == tag) {
                list.push(tag.to_string());
            }
        }
        self.touch(&mut d);
    }

    /// The tags used by remembered files at or inside the given paths (for the delete warning).
    pub fn tags_under(&self, paths: &[String]) -> (Vec<(String, i64)>, i64) {
        let d = self.r();
        let mut counts: HashMap<String, i64> = HashMap::new();
        let mut files = 0;
        for f in d.files.values() {
            if f.tags.is_empty() || f.missing || !paths.iter().any(|p| under_root(&f.path, p)) {
                continue;
            }
            files += 1;
            for t in &f.tags {
                *counts.entry(t.clone()).or_default() += 1;
            }
        }
        let mut out: Vec<(String, i64)> = counts.into_iter().collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| lower(&a.0).cmp(&lower(&b.0))));
        (out, files)
    }

    pub fn prefs(&self) -> Prefs {
        self.r().prefs.clone()
    }

    pub fn set_prefs(&'static self, p: Prefs) {
        let mut d = self.w();
        d.prefs = p;
        self.touch(&mut d);
    }

    pub fn tag_list(&self) -> Vec<TagOut> {
        let d = self.r();
        let mut counts: HashMap<&str, i64> = HashMap::new();
        for f in d.files.values() {
            for t in &f.tags {
                *counts.entry(t.as_str()).or_default() += 1;
            }
        }
        let mut out: Vec<TagOut> = d
            .tags
            .iter()
            .map(|(n, ti)| TagOut { name: n.clone(), color: ti.color.clone(), count: *counts.get(n.as_str()).unwrap_or(&0), used: ti.used, category: ti.category.clone() })
            .collect();
        out.sort_by(|a, b| lower(&a.name).cmp(&lower(&b.name)));
        out
    }
}

/// A tiny logger that writes to tagshelf.log in the data folder.
pub mod log {
    use std::io::Write;
    use std::sync::Mutex;
    static FILE: Mutex<Option<std::fs::File>> = Mutex::new(None);

    pub fn init(dir: &str) {
        let f = std::fs::OpenOptions::new().create(true).append(true).open(crate::util::join(dir, "tagshelf.log")).ok();
        *FILE.lock().unwrap() = f;
    }
    pub fn info(m: &str) {
        write(m);
    }
    pub fn warn(m: &str) {
        write(m);
    }
    fn write(m: &str) {
        if let Some(f) = FILE.lock().unwrap().as_mut() {
            let _ = writeln!(f, "{} {}", crate::util::now_unix(), m);
        }
    }
}
