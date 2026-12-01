//! Browsing and changing the file system: listing, tree, new folder, rename, move, copy.

use crate::platform;
use crate::store::{Library, Pair};
use crate::util::*;
use serde::Serialize;
use std::fs;

fn is_false(b: &bool) -> bool {
    !*b
}
fn is_zero(n: &i64) -> bool {
    *n == 0
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Entry {
    pub n: String,
    pub p: String,
    #[serde(skip_serializing_if = "is_false")]
    pub d: bool,
    pub k: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub x: String,
    pub s: i64,
    pub m: i64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub t: Vec<String>,
    #[serde(skip_serializing_if = "is_zero")]
    pub r: i64,
    #[serde(skip_serializing_if = "is_false")]
    pub h: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub rel: String,
    /// content type ("scene", "story", "series")
    #[serde(skip_serializing_if = "String::is_empty")]
    pub c: String,
    /// left out of playback
    #[serde(skip_serializing_if = "is_false")]
    pub np: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct TreeNode {
    pub name: String,
    pub path: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct Drive {
    pub name: String,
    pub path: String,
    pub kind: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct Place {
    pub name: String,
    pub path: String,
    pub icon: String,
}

pub fn entry_from(dir: &str, name: &str, md: &fs::Metadata) -> Entry {
    let full = join(dir, name);
    let mut e = Entry {
        n: name.to_string(),
        p: full,
        d: md.is_dir(),
        s: md.len() as i64,
        m: mtime_unix(md),
        h: platform::is_hidden(md, name),
        ..Default::default()
    };
    if e.d {
        e.k = "folder".into();
        e.s = 0;
    } else {
        e.x = lower_ext(name);
        e.k = kind_of(&e.x).into();
    }
    e
}

fn odd_type(ft: &fs::FileType) -> bool {
    ft.is_symlink() || (!ft.is_dir() && !ft.is_file())
}

/// Lists a folder (or everything below it when `recursive`). Returns (entries, truncated).
pub fn list_dir(root: &str, recursive: bool, show_hidden: bool, limit: usize, deadline: std::time::Instant) -> ApiResult<(Vec<Entry>, bool)> {
    if !recursive {
        let rd = fs::read_dir(root)?;
        let mut des: Vec<_> = rd.flatten().collect();
        des.sort_by_key(|d| d.file_name()); // alphabetical, like the Go version
        let mut out = Vec::with_capacity(des.len());
        for de in des {
            let name = de.file_name().to_string_lossy().into_owned();
            let Ok(ft) = de.file_type() else { continue };
            let md = if odd_type(&ft) { fs::metadata(de.path()) } else { de.metadata() };
            let Ok(md) = md else { continue };
            let e = entry_from(root, &name, &md);
            if e.h && !show_hidden {
                continue;
            }
            out.push(e);
        }
        return Ok((out, false));
    }
    let mut out = Vec::new();
    let mut truncated = false;
    fs::read_dir(root)?; // report an unreadable root as an error, like the Go version
    // depth-first, lexical order like filepath.WalkDir
    fn walk(root: &str, dir: &str, show_hidden: bool, limit: usize, out: &mut Vec<Entry>, truncated: &mut bool, deadline: std::time::Instant) -> bool {
        if std::time::Instant::now() > deadline {
            return false;
        }
        let Ok(rd) = fs::read_dir(dir) else { return true };
        let mut des: Vec<_> = rd.flatten().collect();
        des.sort_by_key(|d| d.file_name());
        for de in des {
            let name = de.file_name().to_string_lossy().into_owned();
            let Ok(ft) = de.file_type() else { continue };
            if odd_type(&ft) {
                continue;
            }
            let Ok(md) = de.metadata() else { continue };
            if ft.is_dir() {
                if !show_hidden && platform::is_hidden(&md, &name) {
                    continue;
                }
                if !walk(root, &join(dir, &name), show_hidden, limit, out, truncated, deadline) {
                    return false;
                }
                continue;
            }
            if !show_hidden && platform::is_hidden(&md, &name) {
                continue;
            }
            if out.len() >= limit {
                *truncated = true;
                return false;
            }
            let mut e = entry_from(dir, &name, &md);
            if dir != root {
                let cut = root.trim_end_matches(SEP).len() + 1;
                e.rel = dir.get(cut..).unwrap_or("").to_string();
            }
            out.push(e);
        }
        true
    }
    walk(root, root, show_hidden, limit, &mut out, &mut truncated, deadline);
    Ok((out, truncated))
}

pub fn tree_children(path: &str, show_hidden: bool) -> ApiResult<Vec<TreeNode>> {
    let rd = fs::read_dir(path)?;
    let mut out = vec![];
    for de in rd.flatten() {
        let name = de.file_name().to_string_lossy().into_owned();
        let full = join(path, &name);
        let Ok(ft) = de.file_type() else { continue };
        let mut is_dir = ft.is_dir();
        if odd_type(&ft) {
            match fs::metadata(&full) {
                Ok(m) if m.is_dir() => is_dir = true,
                _ => continue,
            }
        }
        if !is_dir {
            continue;
        }
        if let Ok(md) = de.metadata() {
            if !show_hidden && platform::is_hidden(&md, &name) {
                continue;
            }
        }
        out.push(TreeNode { name, path: full });
    }
    out.sort_by(|a, b| natural_cmp(&lower(&a.name), &lower(&b.name)));
    Ok(out)
}

pub fn quick_places() -> Vec<Place> {
    let Some(home) = home_dir() else { return vec![] };
    let mut out = vec![Place { name: "Home".into(), path: home.clone(), icon: "home".into() }];
    let od = std::env::var("OneDrive").unwrap_or_default();
    let opt = |n: &str| {
        let mut l = vec![join(&home, n)];
        if !od.is_empty() {
            l.push(join(&od, n));
        }
        l
    };
    let mut add = |name: &str, icon: &str, cands: Vec<String>| {
        for c in cands {
            if fs::metadata(&c).map(|m| m.is_dir()).unwrap_or(false) {
                out.push(Place { name: name.into(), path: c, icon: icon.into() });
                return;
            }
        }
    };
    add("Desktop", "desktop", opt("Desktop"));
    add("Downloads", "download", vec![join(&home, "Downloads")]);
    add("Documents", "doc", opt("Documents"));
    add("Pictures", "image", opt("Pictures"));
    add("Videos", "video", opt(if cfg!(target_os = "macos") { "Movies" } else { "Videos" }));
    add("Music", "music", opt("Music"));
    out
}

// ---------- names & conflicts ----------

pub fn valid_name(name: &str) -> ApiResult<()> {
    let name = name.trim();
    if name.is_empty() || name == "." || name == ".." {
        return bad("that name is not allowed");
    }
    if name.contains(['\\', '/', '\0']) {
        return bad("a name can't contain slashes");
    }
    if IS_WIN {
        if name.contains(['<', '>', ':', '"', '|', '?', '*']) {
            return bad("a name can't contain any of  < > : \" | ? *");
        }
        if name.ends_with('.') || name.ends_with(' ') {
            return bad("a name can't end with a dot or a space");
        }
    }
    Ok(())
}

pub fn unique_path(dir: &str, name: &str) -> String {
    let p = join(dir, name);
    if !exists(&p) {
        return p;
    }
    let (mut stem, mut ext) = {
        let e = ext_of(name);
        (name[..name.len() - e.len()].to_string(), e)
    };
    if fs::metadata(&p).map(|m| m.is_dir()).unwrap_or(false) {
        stem = name.to_string();
        ext = String::new();
    }
    let mut i = 2;
    loop {
        let p = join(dir, &format!("{stem} ({i}){ext}"));
        if !exists(&p) {
            return p;
        }
        i += 1;
    }
}

pub fn make_dir(parent: &str, name: &str) -> ApiResult<String> {
    valid_name(name)?;
    let p = join(parent, name.trim());
    if exists(&p) {
        return bad("something with that name already exists here");
    }
    fs::create_dir(&p)?;
    Ok(p)
}

pub fn rename_entry(path: &str, new_name: &str) -> ApiResult<String> {
    valid_name(new_name)?;
    let np = join(&dir_name(path), new_name.trim());
    if !same_path(&np, path) && exists(&np) {
        return bad("something with that name already exists here");
    }
    if np == path {
        return Ok(np);
    }
    fs::rename(path, &np)?;
    Ok(np)
}

// ---------- copy / move ----------

fn set_mtime(p: &str, t: std::time::SystemTime) {
    if let Ok(f) = fs::OpenOptions::new().write(true).open(p) {
        let _ = f.set_modified(t);
    } else if let Ok(f) = fs::File::open(p) {
        let _ = f.set_modified(t);
    }
}

fn copy_file(src: &str, dst: &str, md: &fs::Metadata) -> std::io::Result<()> {
    let mut input = fs::File::open(src)?;
    let mut out = fs::OpenOptions::new().write(true).create_new(true).open(dst)?;
    if let Err(e) = std::io::copy(&mut input, &mut out) {
        drop(out);
        let _ = fs::remove_file(dst);
        return Err(e);
    }
    if let Ok(t) = md.modified() {
        let _ = out.set_modified(t);
    }
    Ok(())
}

/// Copies a file or folder and reports every (source, copy) pair so tags can follow.
fn copy_tree(src: &str, dst: &str, pairs: &mut Vec<Pair>) -> std::io::Result<()> {
    let md = fs::metadata(src)?;
    if !md.is_dir() {
        copy_file(src, dst, &md)?;
        pairs.push(Pair { from: src.into(), to: dst.into() });
        return Ok(());
    }
    fs::create_dir(dst)?;
    pairs.push(Pair { from: src.into(), to: dst.into() });
    for de in fs::read_dir(src)? {
        let de = de?;
        let name = de.file_name().to_string_lossy().into_owned();
        copy_tree(&join(src, &name), &join(dst, &name), pairs)?;
    }
    if let Ok(t) = md.modified() {
        set_mtime(dst, t);
    }
    Ok(())
}

fn remove_all(p: &str) -> std::io::Result<()> {
    match fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(p),
        Ok(_) => fs::remove_file(p),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

#[derive(Serialize, Default, Debug)]
pub struct OpResult {
    pub done: Vec<Pair>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<String>,
}

pub fn move_entries(lib: &'static Library, paths: &[String], dest: &str) -> OpResult {
    let mut res = OpResult::default();
    for src in paths {
        let name = base_name(src);
        if same_path(&dir_name(src), dest) {
            continue; // already there
        }
        if fs::metadata(src).map(|m| m.is_dir()).unwrap_or(false) && under_root(dest, src) {
            res.errors.push(format!("can't move “{name}” into itself"));
            continue;
        }
        let dst = unique_path(dest, &name);
        if fs::rename(src, &dst).is_err() {
            // different drive (or locked): copy, then remove the original
            let mut pairs = vec![];
            if let Err(e) = copy_tree(src, &dst, &mut pairs) {
                let _ = remove_all(&dst);
                res.errors.push(format!("couldn't move “{name}”: {}", friendly_io(&e)));
                continue;
            }
            if remove_all(src).is_err() {
                res.errors.push(format!("“{name}” was copied, but the original couldn't be removed"));
            }
        }
        let pr = Pair { from: src.clone(), to: dst };
        lib.relocate(std::slice::from_ref(&pr));
        res.done.push(pr);
    }
    res
}

pub fn copy_entries(lib: &'static Library, paths: &[String], dest: &str) -> OpResult {
    let mut res = OpResult::default();
    for src in paths {
        let name = base_name(src);
        if fs::metadata(src).map(|m| m.is_dir()).unwrap_or(false) && under_root(dest, src) {
            res.errors.push(format!("can't copy “{name}” into itself"));
            continue;
        }
        let dst = unique_path(dest, &name);
        let mut pairs = vec![];
        if let Err(e) = copy_tree(src, &dst, &mut pairs) {
            let _ = remove_all(&dst);
            res.errors.push(format!("couldn't copy “{name}”: {}", friendly_io(&e)));
            continue;
        }
        lib.copy_meta(&pairs);
        res.done.push(Pair { from: src.clone(), to: dst });
    }
    res
}

/// Outside Windows deleted files go to <data>/trash (tests and development); a list in each batch
/// says where every item came from, so undo can put it back.
pub fn trash_fallback(data_dir: &str, paths: &[String]) -> ApiResult<()> {
    let root = join(data_dir, "trash");
    let mut n = now_unix() * 1000;
    let mut dir = join(&root, &n.to_string());
    while exists(&dir) {
        n += 1;
        dir = join(&root, &n.to_string());
    }
    fs::create_dir_all(&dir)?;
    let mut origins = String::new();
    for p in paths {
        let to = unique_path(&dir, &base_name(p));
        fs::rename(p, &to)?;
        origins.push_str(&format!("{}\t{}\n", base_name(&to), p));
    }
    fs::write(join(&dir, ".origins"), origins)?;
    Ok(())
}

/// Puts items deleted by trash_fallback back where they were (the newest copy of each).
pub fn untrash_fallback(data_dir: &str, paths: &[String]) -> (Vec<String>, Vec<String>) {
    let root = join(data_dir, "trash");
    let mut batches: Vec<(i64, String)> = fs::read_dir(&root)
        .map(|rd| rd.flatten().filter_map(|e| Some((e.file_name().to_str()?.parse().ok()?, e.path().to_string_lossy().into_owned()))).collect())
        .unwrap_or_default();
    batches.sort_by(|a, b| b.0.cmp(&a.0));
    let (mut ok, mut errs) = (vec![], vec![]);
    'each: for p in paths {
        for (_, b) in &batches {
            let list = fs::read_to_string(join(b, ".origins")).unwrap_or_default();
            for line in list.lines() {
                if let Some((name, orig)) = line.split_once('\t') {
                    let held = join(b, name);
                    if same_path(orig, p) && exists(&held) {
                        match put_back(&held, p) {
                            Ok(()) => ok.push(p.clone()),
                            Err(e) => errs.push(e),
                        }
                        continue 'each;
                    }
                }
            }
        }
        errs.push(format!("“{}” is not in the trash anymore", base_name(p)));
    }
    (ok, errs)
}

/// Moves `held` to exactly `orig` (its folder is made again if it's gone), unless something is there now.
pub fn put_back(held: &str, orig: &str) -> Result<(), String> {
    if fs::symlink_metadata(orig).is_ok() {
        return Err(format!("couldn't put back “{}”: something with that name is there now", base_name(orig)));
    }
    let _ = fs::create_dir_all(dir_name(orig));
    if fs::rename(held, orig).is_err() {
        let mut pairs = vec![];
        copy_tree(held, orig, &mut pairs).map_err(|e| format!("couldn't put back “{}”: {}", base_name(orig), friendly_io(&e)))?;
        let _ = remove_all(held);
    }
    Ok(())
}

/// A Recycle Bin $I file: version 1 (Vista-8: fixed 260-character path) or 2 (Windows 10+: length + path).
pub fn parse_recycle_info(raw: &[u8]) -> Option<(u64, String)> {
    let u64at = |o: usize| raw.get(o..o + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap()));
    let version = u64at(0)?;
    let when = u64at(16)?;
    let (start, chars) = match version {
        1 => (24, 260),
        2 => (28, u32::from_le_bytes(raw.get(24..28)?.try_into().ok()?) as usize),
        _ => return None,
    };
    let bytes = raw.get(start..(start + chars * 2).min(raw.len()))?;
    let wide: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
    Some((when, String::from_utf16_lossy(&wide)))
}

#[derive(Serialize, Default, Debug)]
pub struct FlattenResult {
    pub done: Vec<Pair>,
    /// the folders that were left empty and removed (deepest first)
    pub removed: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<String>,
}

/// Moves every file inside `dir` (and inside all its subfolders) into `dest`, then removes the folders
/// that ended up empty, `dir` included. Names that clash get " (2)"; tags and marks follow the files.
/// What "Unpack" would move: the files inside `dir` at any depth, and its subfolders.
pub fn count_inside(dir: &str) -> ApiResult<(usize, usize)> {
    if !fs::metadata(dir).map(|m| m.is_dir()).unwrap_or(false) {
        return bad("this folder no longer exists");
    }
    let (mut files, mut dirs) = (0usize, 0usize);
    let mut todo = vec![dir.to_string()];
    while let Some(d) = todo.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                dirs += 1;
                todo.push(e.path().to_string_lossy().into_owned());
            } else {
                files += 1;
            }
        }
    }
    Ok((files, dirs))
}

pub fn flatten(lib: &'static Library, dir: &str, dest: &str, remove_dirs: bool) -> ApiResult<FlattenResult> {
    if !fs::metadata(dir).map(|m| m.is_dir()).unwrap_or(false) {
        return bad("this folder no longer exists");
    }
    if under_root(dest, dir) {
        return bad("can't move a folder's content into itself");
    }
    fn walk(d: &str, files: &mut Vec<String>, dirs: &mut Vec<String>) {
        let Ok(rd) = fs::read_dir(d) else { return };
        let mut kids: Vec<(String, bool)> = rd
            .flatten()
            .map(|e| (e.path().to_string_lossy().into_owned(), e.file_type().map(|t| t.is_dir()).unwrap_or(false)))
            .collect();
        kids.sort_by(|a, b| natural_cmp(&lower(&a.0), &lower(&b.0)));
        for (p, is_dir) in kids {
            if is_dir {
                walk(&p, files, dirs);
                dirs.push(p);
            } else {
                files.push(p);
            }
        }
    }
    let (mut files, mut dirs) = (vec![], vec![]);
    walk(dir, &mut files, &mut dirs);
    dirs.push(dir.to_string());
    let moved = move_entries(lib, &files, dest);
    let mut res = FlattenResult { done: moved.done, removed: vec![], errors: moved.errors };
    if !remove_dirs {
        return Ok(res);
    }
    for d in dirs {
        if fs::remove_dir(&d).is_ok() {
            res.removed.push(d);
        }
    }
    Ok(res)
}

/// Undo of a move: every item goes back to exactly where it was.
pub fn move_back(lib: &'static Library, pairs: &[Pair]) -> OpResult {
    let mut res = OpResult::default();
    for pr in pairs {
        match put_back(&pr.to, &pr.from) {
            Ok(()) => {
                let back = Pair { from: pr.to.clone(), to: pr.from.clone() };
                lib.relocate(std::slice::from_ref(&back));
                res.done.push(back);
            }
            Err(e) => res.errors.push(e),
        }
    }
    res
}

#[cfg(test)]
mod recycle_tests {
    use super::parse_recycle_info;
    fn wide(s: &str) -> Vec<u8> {
        s.encode_utf16().chain([0]).flat_map(|c| c.to_le_bytes()).collect()
    }
    #[test]
    fn v2_and_v1() {
        let p = "D:\\Pics\\a b\\cat.jpg";
        let mut v2 = vec![];
        v2.extend(2u64.to_le_bytes());
        v2.extend(1234u64.to_le_bytes());
        v2.extend(999u64.to_le_bytes());
        v2.extend(((p.encode_utf16().count() + 1) as u32).to_le_bytes());
        v2.extend(wide(p));
        assert_eq!(parse_recycle_info(&v2), Some((999, p.to_string())));
        let mut v1 = vec![];
        v1.extend(1u64.to_le_bytes());
        v1.extend(1234u64.to_le_bytes());
        v1.extend(777u64.to_le_bytes());
        let mut path = wide(p);
        path.resize(520, 0);
        v1.extend(path);
        assert_eq!(parse_recycle_info(&v1), Some((777, p.to_string())));
        assert_eq!(parse_recycle_info(&[1, 2, 3]), None);
    }
}
