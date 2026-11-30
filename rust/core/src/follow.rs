//! Keeping tags when files are moved or renamed outside TagShelf (Windows Explorer, other programs).
//!
//! 1. While TagShelf runs, the drive watcher reports renames and moves: a move on the same drive is a
//!    rename (old name -> new name) and the tags simply follow. A move to another drive is a delete on
//!    one drive and a new file on the other: they are matched by name, size and date.
//! 2. Every tagged item remembers its identity on the drive (NTFS file id), which survives moves and
//!    renames on that drive. When a tagged item has gone missing (e.g. moved while TagShelf was closed),
//!    Windows is asked where that identity is now.

use crate::store::{log, Library, Pair};
use crate::util::*;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// How long a deleted tagged file waits for its copy to appear on another drive (and the other way round).
const MATCH_WINDOW: Duration = Duration::from_secs(180);

struct Seen {
    path: String,
    at: Instant,
}

#[derive(Default)]
struct State {
    /// tagged items deleted recently (maybe moved to another drive), by lower-case name
    gone: HashMap<String, Vec<Seen>>,
    /// items that appeared recently, by lower-case name (the copy can appear before the original goes)
    added: HashMap<String, Vec<Seen>>,
    /// folders that contain tagged items (lower case, with all their parent folders), and the library
    /// revision it was built from
    dirs: HashSet<String>,
    rev: u64,
    built: Option<Instant>,
}

pub struct Follow {
    lib: &'static Library,
    st: Mutex<State>,
}

static F: OnceLock<Follow> = OnceLock::new();

pub fn init(lib: &'static Library) {
    let _ = F.set(Follow { lib, st: Mutex::new(State::default()) });
}

pub fn get() -> Option<&'static Follow> {
    F.get()
}

/// Paths in the Recycle Bin or system folders are not followed (a delete is a move into the bin).
fn ignored(p: &str) -> bool {
    let q = lower(&p.replace('\\', "/"));
    ["/$recycle.bin/", "/system volume information/", "/windows/", "/appdata/local/temp/", "/$extend/"].iter().any(|b| q.contains(b))
}

impl Follow {
    /// Whether something tagged is at `p` or inside it (cheap: answered from a cached set of folders).
    fn tagged_at_or_under(&self, st: &mut State, p: &str) -> bool {
        let d = self.lib.r();
        if d.files.contains_key(&file_id(p)) {
            return true;
        }
        let stale = st.rev != d.rev || st.built.map(|t| t.elapsed() > Duration::from_secs(30)).unwrap_or(true);
        if stale {
            st.dirs.clear();
            for f in d.files.values() {
                let mut cur = f.dir.clone();
                for _ in 0..64 {
                    if cur.is_empty() || !st.dirs.insert(lower(&cur)) {
                        break;
                    }
                    let up = dir_name(&cur);
                    if up == cur {
                        break;
                    }
                    cur = up;
                }
            }
            st.rev = d.rev;
            st.built = Some(Instant::now());
        }
        st.dirs.contains(&lower(p))
    }

    /// Renamed or moved on the same drive (also folders: everything inside follows).
    pub fn renamed(&self, from: &str, to: &str) {
        if same_path(from, to) {
            return;
        }
        if ignored(to) {
            // moved into the Recycle Bin: the tags stay where the item was (restoring brings it back)
            return;
        }
        if ignored(from) {
            return;
        }
        let tagged = {
            let mut st = self.st.lock().unwrap();
            self.tagged_at_or_under(&mut st, from)
        };
        if tagged {
            log::info(&format!("followed outside move: {from} -> {to}"));
            self.lib.relocate(&[Pair { from: from.to_string(), to: to.to_string() }]);
        }
    }

    /// Deleted - or moved to another drive (then a copy appears there).
    pub fn removed(&self, p: &str) {
        if ignored(p) {
            return;
        }
        let mut st = self.st.lock().unwrap();
        if !self.tagged_at_or_under(&mut st, p) {
            return;
        }
        let key = lower(&base_name(p));
        prune(&mut st.added);
        let cand: Vec<String> = st.added.get(&key).map(|v| v.iter().map(|s| s.path.clone()).collect()).unwrap_or_default();
        drop(st);
        for to in cand {
            if self.same_item(p, &to) {
                log::info(&format!("followed move to another drive: {p} -> {to}"));
                self.lib.relocate(&[Pair { from: p.to_string(), to }]);
                return;
            }
        }
        let mut st = self.st.lock().unwrap();
        prune(&mut st.gone);
        st.gone.entry(key).or_default().push(Seen { path: p.to_string(), at: Instant::now() });
    }

    /// A new file or folder appeared (maybe the arriving half of a move from another drive).
    pub fn added(&self, p: &str) {
        if ignored(p) {
            return;
        }
        let key = lower(&base_name(p));
        let mut st = self.st.lock().unwrap();
        prune(&mut st.gone);
        let cand: Vec<String> = st.gone.get(&key).map(|v| v.iter().map(|s| s.path.clone()).collect()).unwrap_or_default();
        if cand.is_empty() {
            prune(&mut st.added);
            let n: usize = st.added.values().map(|v| v.len()).sum();
            if n < 20_000 {
                st.added.entry(key).or_default().push(Seen { path: p.to_string(), at: Instant::now() });
            }
            return;
        }
        drop(st);
        for from in cand {
            if self.same_item(&from, p) {
                log::info(&format!("followed move to another drive: {from} -> {p}"));
                self.lib.relocate(&[Pair { from: from.clone(), to: p.to_string() }]);
                let mut st = self.st.lock().unwrap();
                if let Some(v) = st.gone.get_mut(&key) {
                    v.retain(|s| s.path != from);
                }
                return;
            }
        }
    }

    /// Whether `to` is the item that was at `from`: same kind, and for files the same size and date
    /// (copies to another drive keep the modified date). Folders: same name is enough.
    fn same_item(&self, from: &str, to: &str) -> bool {
        let rec = self.lib.lookup(from);
        let Ok(md) = std::fs::metadata(to) else { return false };
        if exists(from) {
            return false; // the original is still there: a copy, not a move
        }
        match rec {
            Some(f) if f.isdir => md.is_dir(),
            Some(f) => !md.is_dir() && md.len() as i64 == f.size && (mtime_unix(&md) - f.mtime).abs() <= 2,
            None => md.is_dir(), // a folder that only contains tagged items
        }
    }
}

fn prune(m: &mut HashMap<String, Vec<Seen>>) {
    m.retain(|_, v| {
        v.retain(|s| s.at.elapsed() < MATCH_WINDOW);
        !v.is_empty()
    });
}

fn exists(p: &str) -> bool {
    std::fs::symlink_metadata(p).is_ok()
}

// ---------- 2. finding missing items by their identity ----------

/// Tagged items that are missing are looked up by their identity on the drive; found ones get their
/// tags back at the new place. Returns how many were found.
pub fn recover_missing(lib: &'static Library) -> usize {
    let mut missing: Vec<(String, String, bool, i64)> = {
        let d = lib.r();
        d.files.values().filter(|f| f.missing && !f.fid.is_empty()).map(|f| (f.path.clone(), f.fid.clone(), f.isdir, f.size)).collect()
    };
    if missing.is_empty() {
        return 0;
    }
    // folders first: their contents follow with them
    missing.sort_by_key(|m| m.0.len());
    let mut found = 0;
    let mut done: Vec<Pair> = vec![];
    for (path, key, isdir, size) in missing {
        if done.iter().any(|p| map_under(&path, &p.from, &p.to).is_some()) {
            continue; // already moved with its folder
        }
        let Some(np) = crate::platform::path_of_key(&key) else { continue };
        if same_path(&np, &path) {
            continue;
        }
        let Ok(md) = std::fs::metadata(&np) else { continue };
        // the same kind of thing, and a file still has its size (ids are only reused for new files)
        if md.is_dir() != isdir || (!isdir && md.len() as i64 != size && !same_name(&np, &path)) {
            continue;
        }
        // never take over a place that already has its own tags
        if lib.lookup(&np).is_some() {
            continue;
        }
        log::info(&format!("found a moved item by its id: {path} -> {np}"));
        let pair = Pair { from: path, to: np };
        lib.relocate(std::slice::from_ref(&pair));
        done.push(pair);
        found += 1;
    }
    found
}

fn same_name(a: &str, b: &str) -> bool {
    lower(&base_name(a)) == lower(&base_name(b))
}

/// Gives tagged items that don't have one yet their identity (once, in the background).
pub fn fill_keys(lib: &'static Library) {
    let todo: Vec<String> = {
        let d = lib.r();
        d.files.values().filter(|f| f.fid.is_empty() && !f.missing).map(|f| f.path.clone()).collect()
    };
    if todo.is_empty() {
        return;
    }
    let mut keys: Vec<(String, String)> = vec![];
    for p in todo {
        let k = crate::platform::file_key(&p);
        if !k.is_empty() {
            keys.push((p, k));
        }
    }
    let mut d = lib.w();
    for (p, k) in keys {
        if let Some(f) = d.files.get_mut(&file_id(&p)) {
            f.fid = k;
        }
    }
    lib.touch(&mut d);
}

/// Look for missing tagged items now and then (moves made while TagShelf was closed or not watching).
pub fn start(lib: &'static Library, quit: std::sync::Arc<std::sync::atomic::AtomicBool>) {
    init(lib);
    std::thread::spawn(move || {
        lib.check_missing();
        let n = recover_missing(lib);
        if n > 0 {
            lib.check_missing();
        }
        fill_keys(lib);
        let mut waited = 0u64;
        while !quit.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::sleep(Duration::from_secs(5));
            waited += 5;
            if waited >= 300 {
                waited = 0;
                lib.check_missing();
                if recover_missing(lib) > 0 {
                    lib.check_missing();
                }
            }
        }
    });
}
