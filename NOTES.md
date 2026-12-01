# TagShelf - developer notes (for future sessions)

Portable Windows file browser where every file and folder can have many tags, plus a media-center
mode (the Shelf). Owner: jollyeye. Written in Rust (the earlier Go version is in the git history).

## Layout
- rust/core (crate tagshelf-core): everything except the window. A local HTTP/1.1 server (own, std only:
  thread per connection, keep-alive, Range) that serves the embedded web/ interface and a JSON API.
  Also builds `tagshelf-server`, a plain test server for Linux.
- rust/src-tauri: the Windows app. Tauri 2 window(s) pointing at http://127.0.0.1:port/?t=token, tray icon
  with Quit, keeps running in the background when asked, a second start shows the running window.
  Start options: `--data DIR`, `--background`.
- rust/ui: placeholder page Tauri needs (frontendDist); the real interface is web/.
- web/: plain JS globals, no build step (common, ui, state, nav, covers, ctypes, player, content, side,
  viewer, shelf, dialogs, downloads, main). Embedded at build time (rust/core/build.rs).

## Backend (rust/core/src)
- server.rs: routes, security (Host check, per-launch token cookie, `X-TagShelf: 1` on POSTs).
- store.rs: library.json (compatible with the old Go format). Sparse per-file records keyed by sha1(path):
  tags, rating, ctype, noplay, launch. Tags, categories, tag pages (tabs, cover/icon/banner), covers, prefs.
  `FileRec::keep` decides when a record can go. Tags follow in-app moves/renames (relocate).
- fsops.rs: list (recursive listing capped at 40,000 items / 15 s), tree, mkdir, rename, move, copy.
- shelf.rs: the Shelf (home, categories, tag pages with tabs, filters).
- ctypes.rs: content types (see below). covers.rs: folder previews. dims.rs: picture sizes and video lengths cache.
- thumbs.rs: thumbnails (360 px, 900 px for big tiles), fast scaled JPEG decode.
- ai.rs: tag suggestions (image fingerprints + names + tag co-occurrence; suggest only).
- watch.rs: download watcher (whole drive via ReadDirectoryChangesW + Mark of the Web, or chosen folders).
- dups.rs: duplicate finder.
- platform/windows.rs: raw Win32 (Recycle Bin, ShellExecute + foreground, reveal in Explorer, drive watch,
  autostart). platform/other.rs: Linux stand-ins for tests.

## Build and CI
- Windows build: GitHub Actions `rust.yml` (push to main touching rust/**, web/**). Artifact TagShelf-rust-windows-x64.
- vendor.yml / winstd.yml publish helper branches (rust-vendor, rust-winstd) used to build offline in a sandbox:
  `.cargo/config.toml` (gitignored) points to rust/core/vendor; `cargo check --target x86_64-pc-windows-gnu`.

## Data
%AppData%\TagShelf: library.json, thumbs\, frames\ (video frames used as previews), dims.json,
durations.json, vectors.bin.

## Content types (Rust version)
- FileRec.ctype = "scene" | "story" | "series" (set on folders or single files); every image/video without a mark is a Panel. FileRec.noplay = left out of playback. A record is kept while it has tags, rating, ctype or noplay (`FileRec::keep`).
- rust/core/src/ctypes.rs: marking, folder-name detection (`/api/ctype/detect`), Shelf lists (`/api/ctype/page`, `/api/ctype/children`), playlists (`/api/play`: own pictures/videos in natural name order + subfolders marked scene/story as chapters; unmarked subfolders skipped), video lengths (`/api/durations`, cached in durations.json via dims.rs).
- Tags never flow down the tree: a tag on a series folder is only on that folder.
- Tag page tabs can be content-type tabs (PageTab.ctype). Chosen previews for marked single files reuse the folder covers map.
- web/ctypes.js (marks, menus, finder dialog), web/player.js (continuous slideshow, hover previews, chapters), Shelf pages in web/shelf.js (shelfType, openItemPage, itemTile).
- Series folders with exactly the same name (case-sensitive) are one series (`LibData::series_twins`): lists join them (`join_series`, item.paths), the series page lists children of all of them, and tags are kept identical (tag_paths/set_exact_tags expand to twins; marking a folder as series unions the tags).
- Games (ctype "game"): folder -> remembered program (FileRec.launch, relative) / clear favourite of game_programs() (scored: name like folder, 64-bit, size; uninstall/setup/redist marked) / index.html / folder; single file -> Windows. Unclear -> {ask:true} and the page shows a chooser. platform::launch starts with the program's own folder as working folder.

## Moves outside TagShelf (follow.rs)
- Live: the drive watcher (ReadDirectoryChangesW, files + folders) reports renames (old/new name = same-drive move -> relocate) and deletes/adds (a move to another drive: matched by name + size + date within 3 minutes; the original must be gone). Recycle Bin moves are ignored (restore brings the item back to its tags).
- FileRec.fid = NTFS identity (volume serial:file index, from GetFileInformationByHandle). Missing items with a fid are looked up with OpenFileById + GetFinalPathNameByHandleW at start and every 5 minutes (folders first). Linux stand-in: dev:inode, searched under TAGSHELF_ID_ROOT (tests).
- Test hooks (TAGSHELF_DEBUG only): POST /api/debug/fsevent {Kind renamed|removed|added, From, To}, /api/debug/recover.
- Tag rules (LibData.rules, TagRule {when: any-of list (old single string accepted), add: all}): tag_paths expands added tags with `with_rule_tags` (chains, loop-safe). Removing never cascades. Rename/delete keep rules right. API: GET /api/rules, POST /api/rules/set, /api/rules/apply {Index}. UI: Tools > Tag rules (dialogs.js openTagRules).
- Windows drag and drop: dragging in the page (dragstart, S.nativeDrag) calls POST /api/dragout -> Shell::start_drag -> platform::start_drag on the UI thread (SHCreateDataObject + own IDropSource + DoDragDrop). The main window keeps Tauri's drop handler: WindowEvent::DragDrop -> eval tsNativeDrag(kind, paths, x, y) (content.js) -> move (same drive) or copy into the folder under the mouse.
