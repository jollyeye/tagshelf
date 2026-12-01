'use strict';
// Tabs and windows. The title bar is ours: tabs (each shows what is open in it - a folder, a tag page,
// a series... with its icon and colour), a + button, and in the Windows app the window buttons.
// A tab remembers everything about its place: the folder and its back/forward history, the Shelf page
// (and its sub-tab, filters, history), the selection and how far it was scrolled. Switching tabs puts
// all of that back. More windows: "Open in new window", "Move to new window", or drag a tab down out
// of the bar. The main window's tabs come back when TagShelf starts again.

const QS = new URLSearchParams(location.search);
const WIN = QS.get('w') || ''; // this window's name in the app ("main", "w2"...); empty in a plain browser
const TABS = { list: [], cur: '', closed: [], seq: 0, busy: false };
const isMainWindow = () => WIN === 'main' || !WIN;
const curTab = () => TABS.list.find((t) => t.id === TABS.cur);
const winDo = (action, arg) => (WIN ? api('/api/win', { W: WIN, Action: action, Arg: arg || '' }).catch(() => {}) : null);
const clone = (x) => (x == null ? x : JSON.parse(JSON.stringify(x)));

// ---------------------------------------------------------------- what a tab shows
function tabInfo() {
  if (S.mode === 'shelf') {
    if (SH.view === 'tag' && SH.tag) return { name: SH.tag, icon: 'tag', color: tagColor(SH.tag) };
    if (SH.view === 'type' && SH.ctype && CT[SH.ctype]) return { name: CT[SH.ctype].many, icon: CT[SH.ctype].icon, color: CT[SH.ctype].color };
    if (SH.view === 'item' && SH.idata) { const it = SH.idata.item, c = CT[it.c]; return { name: it.n, icon: c ? c.icon : 'folder', color: c ? c.color : '' }; }
    if (SH.view === 'cat') { const c = (S.categories || []).find((x) => x.id === SH.cat); return { name: c ? c.name : 'Uncategorized', icon: 'tags', color: c ? c.color : '#9aa5b8' }; }
    return { name: 'Shelf', icon: 'home', color: '' };
  }
  if (isTagView()) { const t = S.path.slice(4); return { name: t, icon: 'tag', color: tagColor(t) }; }
  if (!S.path) return { name: 'TagShelf', icon: 'folder', color: '' };
  const c = S.selfC && CT[S.selfC];
  const name = baseName(S.path) || S.path;
  return { name, icon: c ? c.icon : 'folder', color: c ? c.color : '' };
}
// a rough label for a tab opened in the background (it fills in properly when shown)
function infoFromLoc(loc) {
  if (loc.mode === 'files') return isTagView(loc.path) ? { name: loc.path.slice(4), icon: 'tag', color: tagColor(loc.path.slice(4)) } : { name: baseName(loc.path) || loc.path, icon: 'folder', color: '' };
  if (loc.view === 'tag') return { name: loc.tag, icon: 'tag', color: tagColor(loc.tag) };
  if (loc.view === 'type' && CT[loc.ctype]) return { name: CT[loc.ctype].many, icon: CT[loc.ctype].icon, color: CT[loc.ctype].color };
  if (loc.view === 'item') return { name: loc.name || baseName(loc.item), icon: loc.c && CT[loc.c] ? CT[loc.c].icon : 'folder', color: loc.c && CT[loc.c] ? CT[loc.c].color : '' };
  if (loc.view === 'cat') { const c = (S.categories || []).find((x) => x.id === loc.cat); return { name: c ? c.name : 'Uncategorized', icon: 'tags', color: c ? c.color : '#9aa5b8' }; }
  return { name: 'Shelf', icon: 'home', color: '' };
}

// ---------------------------------------------------------------- a tab's place: take it, put it back
function tabSnap() {
  const sb = typeof scrollBox === 'function' ? scrollBox() : null;
  return {
    mode: S.mode,
    files: { path: S.path, hist: S.hist.slice(-30), hi: Math.min(S.hi, 29), sel: [...S.sel], scroll: $('#content').scrollTop, f: clone(S.f) },
    shelf: { view: SH.view, cat: SH.cat, tag: SH.tag, tab: SH.tab, ctype: SH.ctype, item: SH.item, hist: SH.hist.slice(-30), pf: clone(SH.pf), q: SH.q || '',
      scroll: sb ? sb.scrollTop : 0, folded: SH.folded || 0, foldKey: SH.foldKey || '' },
  };
}
// a new tab for a place ({mode:'files', path} or {mode:'shelf', view, tag|cat|ctype|item}), keeping the
// other half (the Files folder when opening a Shelf page, and the other way round) from the current tab
function snapFor(loc) {
  const s = tabSnap();
  if (loc.mode === 'files') { s.mode = 'files'; s.files = { path: loc.path, hist: [], hi: -1, sel: loc.select ? [loc.select] : [], scroll: 0, f: null }; }
  else { s.mode = 'shelf'; s.shelf = { view: loc.view || 'home', cat: loc.cat || '', tag: loc.tag || '', tab: loc.tab || 'all', ctype: loc.ctype || '', item: loc.item || '', hist: [], pf: null, q: '', scroll: 0, folded: false, foldKey: '' }; }
  return s;
}
async function tabApply(s) {
  TABS.busy = true;
  try {
    // Files: the folder (also for a Shelf tab, so switching to Files there shows its folder)
    if (s.files.f) S.f = clone(s.files.f);
    S.hist = (s.files.hist || []).slice(); S.hi = s.files.hi == null ? S.hist.length - 1 : s.files.hi;
    if (s.files.path && s.files.path !== S.path) await go(s.files.path, { push: !S.hist.length, keepFilter: !!s.files.f, select: s.files.sel && s.files.sel.length ? s.files.sel : undefined });
    else if (s.files.sel) { S.sel = new Set(s.files.sel.filter((p) => S.byPath.has(p))); }
    if (!S.hist.length && S.path) { S.hist = [S.path]; S.hi = 0; }
    // the Shelf page
    const sh = s.shelf || {};
    Object.assign(SH, { view: sh.view || 'home', cat: sh.cat || '', tag: sh.tag || '', tab: sh.tab || 'all', ctype: sh.ctype || '', item: sh.item || '', q: sh.q || '' });
    SH.hist = (sh.hist || []).slice();
    if (sh.pf) SH.pf = clone(sh.pf);
    SH.folded = +sh.folded || 0; SH.foldKey = sh.foldKey || '';
    if (s.mode === 'shelf') {
      S.mode = 'shelf'; document.body.classList.add('mode-shelf'); closeMenu(); renderNav();
      if (SH.view === 'tag' && SH.tag) await openTagPage(SH.tag, { push: false, tab: SH.tab, keepFilter: true });
      else if (SH.view === 'type' && SH.ctype) await shelfType(SH.ctype, { push: false });
      else if (SH.view === 'item' && SH.item) await openItemPage(SH.item, { push: false });
      else await shelfLoad(true);
      if (sh.pf) { SH.pf = clone(sh.pf); renderShelf(); }
      const b = scrollBox(); if (b) b.scrollTop = sh.scroll || 0;
    } else {
      S.mode = 'files'; document.body.classList.remove('mode-shelf'); renderAll();
      $('#content').scrollTop = s.files.scroll || 0;
      $('#content').focus({ preventScroll: true });
    }
  } finally { TABS.busy = false; }
  tabsUpdate();
}

// ---------------------------------------------------------------- tab actions
function newId() { return 't' + (++TABS.seq) + Math.random().toString(36).slice(2, 6); }
async function newTab(loc, opt = {}) {
  const cur = curTab();
  if (cur) cur.snap = tabSnap();
  const t = { id: newId(), snap: loc ? snapFor(loc) : tabSnap(), info: loc ? infoFromLoc(loc) : tabInfo() };
  const at = cur ? TABS.list.indexOf(cur) + 1 : TABS.list.length;
  TABS.list.splice(at, 0, t);
  if (opt.background) { renderTabs(); saveSessionSoon(); toast('Opened in a new tab'); return t; }
  leaveTabOverlays();
  TABS.cur = t.id;
  renderTabs();
  await tabApply(t.snap);
  return t;
}
// the picture viewer and the player belong to the tab they were opened in
function leaveTabOverlays() { if (viewerOpen()) closeViewer(); if (PL.open) closePlayer(); closeMenu(); }
async function switchTab(id) {
  if (id === TABS.cur || TABS.busy) return;
  const t = TABS.list.find((x) => x.id === id);
  if (!t) return;
  leaveTabOverlays();
  const cur = curTab();
  if (cur) { cur.snap = tabSnap(); cur.info = tabInfo(); }
  TABS.cur = id;
  renderTabs();
  await tabApply(t.snap);
}
async function closeTab(id) {
  const i = TABS.list.findIndex((x) => x.id === id);
  if (i < 0) return;
  const t = TABS.list[i];
  if (t.id === TABS.cur) t.snap = tabSnap();
  TABS.closed.push({ snap: t.snap, info: t.info, at: i });
  if (TABS.closed.length > 25) TABS.closed.shift();
  if (TABS.list.length === 1) { closeWindow(); return; }
  TABS.list.splice(i, 1);
  if (t.id === TABS.cur) {
    leaveTabOverlays();
    const next = TABS.list[Math.min(i, TABS.list.length - 1)];
    TABS.cur = next.id;
    renderTabs();
    await tabApply(next.snap);
  } else { renderTabs(); saveSessionSoon(); }
}
async function reopenClosedTab() {
  const c = TABS.closed.pop();
  if (!c) { toast('No closed tab to reopen'); return; }
  const cur = curTab(); if (cur) cur.snap = tabSnap();
  const t = { id: newId(), snap: c.snap, info: c.info };
  TABS.list.splice(Math.min(c.at, TABS.list.length), 0, t);
  TABS.cur = t.id; renderTabs();
  await tabApply(t.snap);
}
async function closeOtherTabs(id, rightOnly) {
  const i = TABS.list.findIndex((x) => x.id === id);
  const gone = TABS.list.filter((x, j) => x.id !== id && (!rightOnly || j > i));
  for (const g of gone) TABS.closed.push({ snap: g.id === TABS.cur ? tabSnap() : g.snap, info: g.info, at: TABS.list.indexOf(g) });
  TABS.list = TABS.list.filter((x) => !gone.includes(x));
  if (!TABS.list.some((x) => x.id === TABS.cur)) { TABS.cur = id; renderTabs(); await tabApply(TABS.list[0].snap); } else { renderTabs(); saveSessionSoon(); }
}
async function moveTabToWindow(id) {
  const t = TABS.list.find((x) => x.id === id);
  if (!t) return;
  const snap = t.id === TABS.cur ? tabSnap() : t.snap;
  if (TABS.list.length === 1) { toast('This is the only tab - use “New window” to open another'); return; }
  await openWindow(snap);
  const i = TABS.list.indexOf(t);
  TABS.list.splice(i, 1);
  if (t.id === TABS.cur) { const next = TABS.list[Math.min(i, TABS.list.length - 1)]; TABS.cur = next.id; renderTabs(); await tabApply(next.snap); }
  else { renderTabs(); saveSessionSoon(); }
}
const cycleTab = (d) => { const i = TABS.list.findIndex((x) => x.id === TABS.cur); const n = TABS.list.length; if (n > 1) switchTab(TABS.list[(i + d + n) % n].id); };

// ---------------------------------------------------------------- windows
// another window, starting at a place (or a whole tab, with its history)
async function openWindow(locOrSnap) {
  const snap = !locOrSnap ? tabSnap() : (locOrSnap.files ? locOrSnap : snapFor(locOrSnap));
  let r;
  try { r = await api('/api/win/new', { Open: JSON.stringify(snap) }); } catch (e) { fail(e); return; }
  if (!r.opened) window.open(r.url + '&w=b' + Date.now().toString(36), '_blank'); // a plain browser: a browser window (not the main one)
}
function closeWindow() {
  saveSessionNow();
  if (WIN) winDo('close'); else window.close();
}
// open a place in a new tab (foreground) / in the background (middle click)
const openInTab = (loc, background) => newTab(loc, { background });
const locOfFolder = (p) => ({ mode: 'files', path: p });
// the two entries every "open" menu gets
function tabItems(loc, what) {
  return [
    { label: what ? `Open ${what} in a new tab` : 'Open in new tab', icon: 'plus', fn: () => openInTab(loc) },
    { label: what ? `Open ${what} in a new window` : 'Open in new window', icon: 'ext', fn: () => openWindow(loc) },
  ];
}
// what a clicked element leads to, for a middle click (a background tab) or Ctrl+click (a new tab)
function tabLocOf(el) {
  const x = el.closest('[data-tabloc], #content [data-dir], #nav .trow[data-path], .scard[data-tag], .ctrow-n[data-ctype], #nav .nrow[data-cat], #nav .nrow[data-home]');
  if (!x) return null;
  const d = x.dataset;
  if (d.tabloc) { try { return JSON.parse(d.tabloc); } catch (e) { return null; } }
  if (d.dir) return locOfFolder(d.p);
  if (d.path) return locOfFolder(d.path);
  if (d.tag) return { mode: 'shelf', view: 'tag', tag: d.tag };
  if (d.ctype) return { mode: 'shelf', view: 'type', ctype: d.ctype };
  if (d.cat != null) return { mode: 'shelf', view: 'cat', cat: d.cat };
  if (d.home) return { mode: 'shelf', view: 'home' };
  return null;
}
document.addEventListener('mousedown', (e) => { if (e.button === 1 && tabLocOf(e.target)) e.preventDefault(); }, true); // no autoscroll
document.addEventListener('auxclick', (e) => {
  if (e.button !== 1 || e.target.closest('#tabbar')) return;
  const loc = tabLocOf(e.target);
  if (!loc) return;
  e.preventDefault(); e.stopPropagation();
  openInTab(loc, true);
}, true);

// ---------------------------------------------------------------- after every navigation
let titleT = 0;
function tabsUpdate() {
  const t = curTab();
  if (!t || TABS.busy) return;
  t.info = tabInfo();
  renderTabs();
  const title = t.info.name + ' - TagShelf';
  if (document.title !== title) { document.title = title; clearTimeout(titleT); titleT = setTimeout(() => winDo('title', title), 150); }
  setWindowIcon(t.info);
  saveSessionSoon();
}

// the window's icon (taskbar, Alt+Tab; the page's icon in a browser) is the tab's: the folder, or the
// content type / tag / category badge in its colour
let iconKey = '';
async function setWindowIcon(info) {
  const color = info.color || (info.icon === 'folder' ? '' : '#7c9cff');
  const key = (info.icon || 'folder') + '|' + color;
  if (key === iconKey) return;
  iconKey = key;
  const N = 64, cv = document.createElement('canvas');
  cv.width = cv.height = N;
  const g = cv.getContext('2d');
  const svg = (stroke, size, width) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" width="${size}" height="${size}" fill="none" stroke="${stroke}" stroke-width="${width}" stroke-linecap="round" stroke-linejoin="round">${ICONS[info.icon] || ICONS.folder}</svg>`;
  let pic, size;
  if (color) {
    g.fillStyle = color;
    g.beginPath(); g.roundRect ? g.roundRect(2, 2, N - 4, N - 4, 14) : g.rect(2, 2, N - 4, N - 4); g.fill();
    pic = svg('#ffffff', size = 42, 2.2);
  } else {
    // a folder: Explorer-like yellow, filled
    pic = svg('#c98f12', size = 62, 1.6).replace('fill="none"', 'fill="#f2c14e"');
  }
  const img = new Image();
  img.src = 'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(pic);
  try { await img.decode(); } catch (e) { return; }
  if (iconKey !== key) return;
  g.drawImage(img, (N - size) / 2, (N - size) / 2, size, size);
  // in a browser: the page's icon
  let link = document.querySelector('link[rel="icon"]');
  if (!link) { link = document.createElement('link'); link.rel = 'icon'; document.head.append(link); }
  link.href = cv.toDataURL('image/png');
  // in the app: the window's icon, as raw RGBA pixels
  if (WIN) {
    const px = g.getImageData(0, 0, N, N).data;
    let bin = '';
    for (let i = 0; i < px.length; i += 8192) bin += String.fromCharCode.apply(null, px.subarray(i, i + 8192));
    winDo('icon', N + ':' + btoa(bin));
  }
}

// the main window's tabs come back next time
const saveSessionSoon = debounce(saveSessionNow, 800);
function saveSessionNow() {
  if (!isMainWindow() || !TABS.list.length) return;
  const cur = curTab();
  if (cur && !TABS.busy) cur.snap = tabSnap();
  S.session = { tabs: TABS.list.map((t) => ({ snap: t.snap, info: t.info })), active: Math.max(0, TABS.list.findIndex((t) => t.id === TABS.cur)) };
  saveSettingsSoon();
}

async function initTabs() {
  let open = null;
  try { open = QS.get('open') ? JSON.parse(QS.get('open')) : null; } catch (e) { open = null; }
  if (open && open.files) {
    const t = { id: newId(), snap: open, info: infoFromLoc(open.mode === 'files' ? { mode: 'files', path: open.files.path } : { mode: 'shelf', ...open.shelf }) };
    TABS.list = [t]; TABS.cur = t.id; renderTabs();
    await tabApply(open);
    return;
  }
  const ss = isMainWindow() && S.session && Array.isArray(S.session.tabs) ? S.session.tabs.filter((x) => x && x.snap && x.snap.files) : [];
  if (ss.length) {
    TABS.list = ss.map((x) => ({ id: newId(), snap: x.snap, info: x.info || { name: '…', icon: 'folder' } }));
    const a = TABS.list[Math.min(S.session.active || 0, TABS.list.length - 1)];
    TABS.cur = a.id; renderTabs();
    await tabApply(a.snap);
    return;
  }
  const t = { id: newId(), snap: tabSnap(), info: tabInfo() };
  TABS.list = [t]; TABS.cur = t.id;
  tabsUpdate();
}

// ---------------------------------------------------------------- the title bar
function tabMenu2(x, y, t) {
  const i = TABS.list.indexOf(t);
  menu(x, y, [
    { label: 'New tab', icon: 'plus', key: 'Ctrl+T', fn: () => newTab() },
    { label: 'Duplicate tab', icon: 'copy', fn: () => { switchTab(t.id).then(() => newTab()); } },
    { label: 'Move to new window', icon: 'ext', fn: () => moveTabToWindow(t.id), disabled: TABS.list.length < 2 },
    { label: 'New window', icon: 'ext', key: 'Ctrl+N', fn: () => openWindow() },
    '-',
    { label: 'Close tab', icon: 'x', key: 'Ctrl+W', fn: () => closeTab(t.id) },
    { label: 'Close other tabs', fn: () => closeOtherTabs(t.id), disabled: TABS.list.length < 2 },
    { label: 'Close tabs to the right', fn: () => closeOtherTabs(t.id, true), disabled: i >= TABS.list.length - 1 },
    { label: 'Reopen closed tab', icon: 'refresh', key: 'Ctrl+Shift+T', fn: reopenClosedTab, disabled: !TABS.closed.length },
  ]);
}

function tabEl(t) {
  const info = t.info || { name: '…', icon: 'folder' };
  const el = h('div', { class: 'wtab' + (t.id === TABS.cur ? ' on' : ''), title: info.name, dataset: { id: t.id }, style: info.color ? { '--tc': info.color } : {} },
    h('span', { class: 'wtico' + (info.color ? ' col' : info.icon === 'folder' || !info.icon ? ' folder' : '') }, icon(info.icon || 'folder', info.color ? 12 : 15)),
    h('span', { class: 'wtname' }, info.name),
    h('button', { class: 'wtx', title: 'Close tab (Ctrl+W)', onmousedown: (e) => e.stopPropagation(), onclick: (e) => { e.stopPropagation(); closeTab(t.id); } }, '×'));
  el.addEventListener('auxclick', (e) => { if (e.button === 1) { e.preventDefault(); closeTab(t.id); } });
  el.addEventListener('mousedown', (e) => { if (e.button === 1) e.preventDefault(); });
  el.addEventListener('contextmenu', (e) => { e.preventDefault(); tabMenu2(e.clientX, e.clientY, t); });
  el.addEventListener('pointerdown', (e) => tabPointer(e, t, el));
  return el;
}

// press: switch; drag sideways: reorder; drag down out of the bar: a new window with this tab
function tabPointer(e, t, el) {
  if (e.button !== 0 || e.target.closest('.wtx')) return;
  const x0 = e.clientX, y0 = e.clientY;
  let moved = false, out = false;
  el.setPointerCapture(e.pointerId);
  const bar = $('#tabbar');
  const move = (ev) => {
    const dx = ev.clientX - x0, dy = ev.clientY - y0;
    if (!moved && Math.abs(dx) < 6 && Math.abs(dy) < 6) return;
    moved = true;
    el.classList.add('dragging');
    el.style.transform = `translate(${dx}px, ${Math.max(0, dy)}px)`;
    out = TABS.list.length > 1 && ev.clientY > bar.getBoundingClientRect().bottom + 40;
    el.classList.toggle('tearing', out);
    if (out) return;
    // reorder: the tab goes where the pointer is among the others
    const others = [...bar.querySelectorAll('.wtab')].filter((x) => x !== el);
    let at = 0;
    for (const o of others) { const r = o.getBoundingClientRect(); if (ev.clientX > r.left + r.width / 2) at++; }
    const from = TABS.list.indexOf(t);
    const list = TABS.list.filter((x) => x !== t);
    list.splice(at, 0, t);
    if (list.indexOf(t) !== from) {
      TABS.list = list;
      const x1 = el.getBoundingClientRect().left - (ev.clientX - x0);
      renderTabs(t.id);
      const nel = bar.querySelector(`.wtab[data-id="${t.id}"]`);
      if (nel) { nel.classList.add('dragging'); const nx = nel.getBoundingClientRect().left; nel.style.transform = `translate(${x1 + (ev.clientX - x0) - nx}px, 0)`; el.replaceWith(nel); }
    }
  };
  const up = (ev) => {
    removeEventListener('pointermove', move); removeEventListener('pointerup', up);
    if (!moved) { switchTab(t.id); return; }
    if (out) { moveTabToWindow(t.id); return; }
    renderTabs(); saveSessionSoon();
  };
  addEventListener('pointermove', move); addEventListener('pointerup', up);
}

function renderTabs() {
  const bar = $('#tabbar');
  if (!bar) return;
  const kids = TABS.list.map(tabEl);
  kids.push(h('button', { class: 'wtnew', title: 'New tab (Ctrl+T)', onclick: () => newTab() }, icon('plus', 15)));
  kids.push(h('div', { class: 'wtspace' }));
  if (S.frame) {
    kids.push(h('div', { class: 'wbtns' },
      h('button', { class: 'wb', title: 'Minimize', onclick: () => winDo('minimize') }, h('i', { class: 'wb-min' })),
      h('button', { class: 'wb', title: 'Maximize / restore', onclick: () => winDo('maximize') }, h('i', { class: 'wb-max' })),
      h('button', { class: 'wb close', title: 'Close window', onclick: () => closeWindow() }, h('i', { class: 'wb-x' }))));
  }
  bar.replaceChildren(...kids);
  bar.classList.toggle('many', TABS.list.length > 6);
}

// the empty part of the bar moves the window; double-click maximizes
function initTitleBar() {
  const bar = $('#tabbar');
  bar.addEventListener('mousedown', (e) => {
    if (e.button !== 0) return;
    if (!(e.target === bar || e.target.classList.contains('wtspace'))) return;
    e.preventDefault();
    // the second press of a double-click maximizes/restores (the drag of the first one ate the dblclick)
    winDo(e.detail === 2 ? 'maximize' : 'drag');
  });
  document.body.classList.toggle('framed', !!S.frame);
}

// keys: Ctrl+T new tab, Ctrl+W close, Ctrl+Tab / Ctrl+Shift+Tab (or Ctrl+PageDown / PageUp) next/previous,
// Ctrl+Shift+T reopen closed, Ctrl+N new window
function tabKey(e) {
  if (!e.ctrlKey || e.altKey) return false;
  const k = e.key.toLowerCase();
  if (k === 't' && !e.shiftKey) { newTab(); return true; }
  if (k === 't' && e.shiftKey) { reopenClosedTab(); return true; }
  if (k === 'w' && !e.shiftKey) { closeTab(TABS.cur); return true; }
  if (k === 'n' && !e.shiftKey) { openWindow(); return true; }
  if (e.key === 'Tab') { cycleTab(e.shiftKey ? -1 : 1); return true; }
  if (e.key === 'PageDown') { cycleTab(1); return true; }
  if (e.key === 'PageUp') { cycleTab(-1); return true; }
  return false;
}
