'use strict';

const $ = (s, el = document) => el.querySelector(s);
const $$ = (s, el = document) => [...el.querySelectorAll(s)];
const host = window.chrome && window.chrome.webview;
const send = (msg) => host && host.postMessage(msg);

const app = $('#app');
let state = window.__PSB__ || { tabs: [], active: null, nav: null, settings: {}, app: {} };
let overlay = null;      // 'cmd' | 'settings' | 'passwords' | 'menu' | 'morph' | null
let pending = null;      // data for a UI-initiated overlay, applied when the host opens it
let cmdMode = 'new';
let cmdItems = [];
let cmdSel = 0;
let completeSeq = 0;
let hist = [];
let dragging = null;

const reduced = matchMedia('(prefers-reduced-motion: reduce)').matches;

function svg(id) {
  return `<svg><use href="#i-${id}"/></svg>`;
}

function esc(s) {
  return String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
}


function mode() {
  const s = state.settings;
  return s.folded ? 'compact' : (s.layout === 'horizontal' ? 'horizontal' : 'vertical');
}

function applyMode() {
  app.classList.remove('vertical', 'horizontal', 'compact');
  app.classList.add(mode());
}

function insets() {
  const r = $('#slot').getBoundingClientRect();
  return { l: r.left, t: r.top, r: innerWidth - r.right, b: innerHeight - r.bottom };
}

let lastInsets = '';
function reportLayout() {
  const i = insets();
  const key = JSON.stringify(i);
  if (key !== lastInsets) {
    lastInsets = key;
    send({ t: 'layout', insets: i });
  }
}


function letter(t) {
  const h = (t.host || t.title || '?').replace(/^www\./, '');
  return (h[0] || '?').toUpperCase();
}

function favHtml(t) {
  if (t.fav) return `<span class="fav has-img"><img src="psb://ui/fav/${esc(t.fav)}" alt=""></span>`;
  const hue = [...(t.host || 'x')].reduce((a, c) => (a * 31 + c.charCodeAt(0)) % 360, 7);
  return `<span class="fav" style="background:hsl(${hue} 45% 62%)">${esc(letter(t))}</span>`;
}

function tabHtml(t) {
  const snd = t.audio ? `<button class="snd" data-mute title="${t.muted ? 'Unmute' : 'Mute'}">${svg(t.muted ? 'muted' : 'audio')}</button>` : '';
  return `${favHtml(t)}<span class="ttl">${esc(t.title || t.url || 'New tab')}</span>${snd}<button class="x" title="Close (Ctrl+W)">${svg('x')}</button><i class="read"></i><i class="bar"></i>`;
}

function rowClass(t, base) {
  return [base, t.active && 'active', t.private && 'private', t.loading && 'loading', t.life].filter(Boolean).join(' ');
}

const nodes = new Map();

function renderWorkspaces() {
  const box = $('#workspaces');
  if (!box) return;
  const list = state.settings.workspaces || ['Personal', 'Work', 'Dev'];
  const active = state.settings.activeWorkspace || list[0];
  box.innerHTML = list.map((w) => {
    const count = state.tabs.filter((t) => (t.workspace || 'Personal') === w).length;
    return `<button class="ws-pill${w === active ? ' on' : ''}" data-ws="${esc(w)}">${esc(w)}${count ? `<span>${count}</span>` : ''}</button>`;
  }).join('');
}

function renderTabs() {
  renderWorkspaces();
  const list = $('#tabs');
  const pins = $('#pinned');
  const before = new Map();
  for (const [id, el] of nodes) before.set(id, el.getBoundingClientRect());

  const activeWs = state.settings.activeWorkspace || 'Personal';
  const seen = new Set();
  const normal = [];
  const pinned = [];
  for (const t of state.tabs) {
    if ((t.workspace || 'Personal') !== activeWs) continue;
    seen.add(t.id);
    let el = nodes.get(t.id);
    const kind = t.pinned ? 'pin' : 'tab';
    const sig = JSON.stringify([t.title, t.url, t.fav, t.audio, t.muted, t.pinned]);
    if (!el || el.dataset.kind !== kind) {
      el?.remove();
      el = document.createElement(t.pinned ? 'div' : 'li');
      el.dataset.id = t.id;
      el.dataset.kind = kind;
      el.dataset.fresh = '1';
      nodes.set(t.id, el);
    }
    if (el.dataset.sig !== sig) {
      el.innerHTML = t.pinned ? `${favHtml(t)}<i class="bar"></i>` : tabHtml(t);
      el.dataset.sig = sig;
      el.title = t.title || t.url;
    }
    el.className = rowClass(t, kind);
    const bar = $('.bar', el);
    if (bar) bar.style.transform = `scaleX(${t.loading ? Math.max(0.08, t.progress) : 1})`;
    const read = $('.read', el);
    if (read) read.style.transform = `scaleX(${t.scroll || 0})`;
    (t.pinned ? pinned : normal).push(el);
  }
  for (const [id, el] of nodes) {
    if (!seen.has(id)) {
      nodes.delete(id);
      el.remove();
    }
  }
  if (!dragging) {
    syncChildren(list, normal);
    syncChildren(pins, pinned);
  }

  // FLIP: rows that moved slide from where they were; new rows reveal.
  if (reduced) return;
  for (const [id, el] of nodes) {
    if (dragging && dragging.el === el) continue;
    if (el.dataset.fresh) {
      delete el.dataset.fresh;
      if (before.size) {
        el.animate([
          { opacity: 0, transform: 'translateX(-8px)', clipPath: 'inset(0 100% 0 0)' },
          { opacity: 1, transform: 'none', clipPath: 'inset(0 0 0 0)' },
        ], { duration: 140, easing: 'cubic-bezier(.16,1,.3,1)' });
      }
      continue;
    }
    const a = before.get(id);
    if (!a) continue;
    const b = el.getBoundingClientRect();
    const dx = a.left - b.left;
    const dy = a.top - b.top;
    if (Math.abs(dx) > 0.5 || Math.abs(dy) > 0.5) {
      el.animate([{ transform: `translate(${dx}px, ${dy}px)` }, { transform: 'none' }],
        { duration: 220, easing: 'cubic-bezier(.16,1,.3,1)' });
    }
  }
}

function syncChildren(parent, els) {
  els.forEach((el, i) => {
    if (parent.children[i] !== el) parent.insertBefore(el, parent.children[i] || null);
  });
  while (parent.children.length > els.length) parent.lastElementChild.remove();
}

function onTabPointer(e) {
  const el = e.target.closest('[data-id]');
  if (!el) return;
  const id = Number(el.dataset.id);
  if (e.button === 1) {
    e.preventDefault();
    send({ t: 'close', id });
    return;
  }
  if (e.button !== 0) return;
  if (e.target.closest('.x')) return send({ t: 'close', id });
  if (e.target.closest('[data-mute]')) return send({ t: 'mute', id });
  if (el.dataset.kind === 'pin') return send({ t: 'switch', id });

  const horizontal = app.classList.contains('horizontal');
  const axis = (r) => (horizontal ? r.left : r.top);
  const length = (r) => (horizontal ? r.width : r.height);
  const start = horizontal ? e.clientX : e.clientY;
  const base = axis(el.getBoundingClientRect());
  let offset = 0;
  let moved = false;
  el.setPointerCapture(e.pointerId);
  const move = (ev) => {
    const pos = horizontal ? ev.clientX : ev.clientY;
    if (!moved && Math.abs(pos - start) < 5) return;
    if (!moved) {
      moved = true;
      dragging = { el, id };
      el.classList.add('dragging');
    }
    const desired = base + (pos - start);
    const size = length(el.getBoundingClientRect());
    const centre = desired + size / 2;
    const mid = (n) => { const b = n.getBoundingClientRect(); return axis(b) + length(b) / 2; };
    const next = el.nextElementSibling;
    const prev = el.previousElementSibling;
    // Swap with a neighbour once the dragged row's centre passes its midpoint.
    if (next && centre > mid(next)) flipSwap(next, () => el.parentElement.insertBefore(next, el));
    else if (prev && centre < mid(prev)) flipSwap(prev, () => el.parentElement.insertBefore(el, prev));
    const natural = axis(el.getBoundingClientRect()) - offset;
    offset = desired - natural;
    el.style.transform = horizontal ? `translateX(${offset}px)` : `translateY(${offset}px)`;
  };
  const up = () => {
    el.removeEventListener('pointermove', move);
    el.removeEventListener('pointerup', up);
    el.removeEventListener('pointercancel', up);
    if (!moved) return send({ t: 'switch', id });
    el.classList.remove('dragging');
    const from = el.style.transform;
    el.style.transform = '';
    if (!reduced) el.animate([{ transform: from }, { transform: 'none' }], { duration: 220, easing: 'cubic-bezier(.16,1,.3,1)' });
    const order = [...$('#tabs').children].map((n) => Number(n.dataset.id));
    const pinnedCount = state.tabs.filter((t) => t.pinned).length;
    dragging = null;
    send({ t: 'move', id, to: pinnedCount + order.indexOf(id) });
  };
  el.addEventListener('pointermove', move);
  el.addEventListener('pointerup', up);
  el.addEventListener('pointercancel', up);
}

function flipSwap(other, swap) {
  const a = other.getBoundingClientRect();
  swap();
  const b = other.getBoundingClientRect();
  if (reduced) return;
  other.animate([{ transform: `translate(${a.left - b.left}px, ${a.top - b.top}px)` }, { transform: 'none' }],
    { duration: 180, easing: 'cubic-bezier(.16,1,.3,1)' });
}


function renderNav() {
  const n = state.nav;
  const omni = $('#omni');
  omni.classList.toggle('has-url', !!(n && n.url));
  omni.classList.toggle('loading', !!(n && n.loading));
  omni.classList.toggle('private', !!(n && n.private));
  $('.lead', omni).textContent = n ? n.lead : '';
  $('.site', omni).textContent = n ? n.site : '';
  $('.rest', omni).textContent = n ? n.rest : '';
  const active = state.tabs.find((t) => t.active);
  $('.load', omni).style.transform = `scaleX(${active && active.loading ? Math.max(0.08, active.progress) : 1})`;

  $('#back').disabled = !(n && n.back);
  $('#fwd').disabled = !(n && n.fwd);
  $('#reload use').setAttribute('href', n && n.loading ? '#i-stop' : '#i-reload');
  $('#reload').title = n && n.loading ? 'Stop' : 'Reload (Ctrl+R)';

  const sh = $('#shield');
  const off = state.settings.shield === 'off';
  const paused = !!(n && n.paused);
  sh.classList.toggle('off', off);
  sh.classList.toggle('paused', paused);
  $('use', sh).setAttribute('href', off || paused ? '#i-shield-off' : '#i-shield');
  const count = n ? n.blocked : 0;
  const c = $('.count', sh);
  c.textContent = count > 99 ? '99+' : count;
  c.classList.toggle('show', count > 0 && !off && !paused);
  sh.title = off ? 'Shield is off' : paused ? `Shield paused on ${n.host}. Click to resume.` : `Shield: ${count} blocked on this page. Click to pause for this site.`;
  sh.hidden = !n;

  const bmBtn = $('#bm-btn');
  const rdBtn = $('#reader-btn');
  if (bmBtn && rdBtn) {
    const hasWeb = !!(n && n.url && /^https?:\/\//i.test(n.url));
    bmBtn.hidden = !hasWeb;
    rdBtn.hidden = !hasWeb;
    const saved = hasWeb && (state.settings.bookmarks || []).some((b) => b.url === n.url);
    bmBtn.classList.toggle('on', saved);
  }

  $('#caps .title').textContent = active ? (active.title || '') : '';
  document.title = active ? `${active.title} - PS Browser` : 'PS Browser';

  const a = state.app;
  app.classList.toggle('max', !!a.max);
  $('[data-win="max"] use').setAttribute('href', a.max ? '#i-restore' : '#i-max');
  $('[data-win="max"]').title = a.max ? 'Restore' : 'Maximize';
  app.classList.toggle('no-fill', !state.settings.progressFill);
  $('#empty').hidden = state.tabs.length > 0;

  const pill = $('#update-pill');
  pill.hidden = !a.updateReady;
  pill.textContent = a.updateReady ? `Restart for ${a.updateReady}` : '';
  $('#fold').title = state.settings.folded ? 'Show sidebar (Ctrl+B)' : 'Hide sidebar (Ctrl+B)';

  const theme = state.settings.theme || 'dark';
  if (document.documentElement.dataset.theme !== theme) document.documentElement.dataset.theme = theme;
  renderOffer();
  renderPerm();
}

function renderPerm() {
  const p = state.perm;
  const bar = $('#perm');
  if (!bar) return;
  const had = app.classList.contains('has-perm');
  if (p) {
    $('.perm-text', bar).innerHTML = `<b>${esc(p.origin)}</b> wants to use your ${esc(p.label)}`;
  }
  bar.hidden = !p;
  app.classList.toggle('has-perm', !!p);
  if (had !== !!p && !overlay) requestAnimationFrame(reportLayout);
}

function renderOffer() {
  const o = state.offer;
  const bar = $('#offer');
  const had = app.classList.contains('has-offer');
  if (o) {
    const who = o.username ? `<b>${esc(o.username)}</b> on ${esc(o.host)}` : `<b>${esc(o.host)}</b>`;
    $('.offer-text', bar).innerHTML = (o.update ? `Update the saved password for ${who}?` : `Save password for ${who}?`) +
      (o.bitwarden ? '<span>to Bitwarden</span>' : '');
    $('[data-offer="save"]', bar).textContent = o.update ? 'Update' : 'Save';
  }
  bar.hidden = !o;
  app.classList.toggle('has-offer', !!o);
  if (had !== !!o && !overlay) requestAnimationFrame(reportLayout);
}

function renderSettings() {
  const s = state.settings;
  const a = state.app;
  for (const seg of $$('#settings .seg')) {
    const key = seg.dataset.set;
    const val = key ? String(s[key]) : s.layout;
    for (const b of seg.children) b.classList.toggle('on', b.dataset.v === val);
  }
  for (const t of $$('#settings .toggle')) t.classList.toggle('on', !!s[t.dataset.set]);
  $('#never-list').innerHTML = (s.neverSave || []).length
    ? `<p class="note">Never offer to save on:</p>${s.neverSave.map((o) => `<span class="chip">${esc(o.replace(/^https?:\/\//, ''))}<button data-unnever="${esc(o)}" title="Remove">${svg('x')}</button></span>`).join('')}`
    : '';
  $('#paused-list').innerHTML = (s.paused || []).length
    ? `<p class="note">Shield is paused on:</p>${s.paused.map((h) => `<span class="chip">${esc(h)}<button data-unpause="${esc(h)}" title="Resume">${svg('x')}</button></span>`).join('')}`
    : '';
  const permChips = [];
  for (const [origin, map] of Object.entries(s.permissions || {})) {
    for (const [kind, decision] of Object.entries(map || {})) {
      permChips.push(`<span class="chip">${esc(origin)} · ${esc(kind)}: ${esc(decision)}<button data-clear-perm="${esc(origin)}" data-perm-kind="${esc(kind)}" title="Reset">${svg('x')}</button></span>`);
    }
  }
  $('#perm-list').innerHTML = permChips.length ? `<p class="note">Site permissions:</p>${permChips.join('')}` : '';
  $('#about-version').textContent = a.version || '';
  $('#about-credit').textContent = a.credit || '';
  $('#about-meta').textContent = `${a.copyright || ''} · MIT License · WebView2 ${a.engine || ''}`;
  $('#install-row').hidden = !!a.installed;
  const st = $('#update-status');
  st.textContent = a.updateReady ? `Version ${a.updateReady} is ready` : a.updateNote ? 'Last check failed' : `Version ${a.version}`;
  $('#check-updates').textContent = a.updateReady ? 'Restart now' : 'Check now';
}

let installShown = false;
function render() {
  renderTabs();
  renderNav();
  renderSettings();
  renderSpeedDial();
  if (overlay === 'downloads') renderDownloads();
  if (overlay === 'bookmarks') renderBookmarks();
  if (state.app.askInstall && !installShown) {
    installShown = true;
    toast('Install PS Browser for this user?', [
      { label: 'Install', primary: true, run: () => send({ t: 'install' }) },
      { label: 'Not now', run: () => send({ t: 'portable' }) },
    ], 0);
  }
}


function showSnap(src) {
  const img = $('#snap');
  if (src === 'keep') return Promise.resolve(!img.hidden);
  if (!src) {
    img.hidden = true;
    return Promise.resolve(false);
  }
  img.src = src;
  img.hidden = false;
  return img.decode().then(() => true, () => true);
}

function hideSnap() {
  const img = $('#snap');
  img.hidden = true;
  img.removeAttribute('src');
}

async function hostOpened(what, snap) {
  await showSnap(snap);
  send({ t: 'hide' });
  const kind = ['settings', 'menu', 'passwords', 'downloads', 'bookmarks'].includes(what) ? what : 'cmd';
  if (overlay && overlay !== kind) closeSections();
  overlay = kind;
  app.classList.add('dim');
  if (what === 'menu') {
    app.classList.remove('dim');
    openMenu();
    return;
  }
  if (what === 'settings') {
    renderSettings();
    reveal($('#settings'));
    return;
  }
  if (what === 'passwords') {
    openPasswords();
    return;
  }
  if (what === 'downloads') {
    renderDownloads();
    reveal($('#downloads'));
    return;
  }
  if (what === 'bookmarks') {
    renderBookmarks();
    reveal($('#bookmarks'));
    return;
  }
  openCmd(what);
}

function reveal(section) {
  section.hidden = false;
  requestAnimationFrame(() => requestAnimationFrame(() => section.classList.add('open')));
}

function closeSections() {
  for (const s of $$('.overlay')) {
    s.classList.remove('open');
    s.hidden = true;
  }
}

function closeOverlay() {
  if (!overlay || overlay === 'morph') return;
  if (overlay === 'passwords') maskAll();
  overlay = null;
  app.classList.remove('dim');
  const open = $$('.overlay.open');
  for (const s of open) s.classList.remove('open');
  setTimeout(() => {
    if (overlay) return;
    closeSections();
    send({ t: 'thaw', insets: insets() });
  }, reduced ? 0 : 140);
}

async function morph(msg) {
  overlay = 'morph';
  closeSections();
  app.classList.remove('dim');
  await showSnap(msg.snap);
  send({ t: 'hide' });
  state.settings.layout = msg.layout;
  state.settings.folded = msg.folded;
  const done = () => {
    overlay = null;
    lastInsets = '';
    send({ t: 'thaw', insets: insets() });
  };
  if (document.startViewTransition && !reduced) {
    const vt = document.startViewTransition(() => { applyMode(); renderTabs(); });
    vt.finished.then(done, done);
  } else {
    applyMode();
    renderTabs();
    done();
  }
}


const looksLikeUrl = (q) => /^[a-z][a-z0-9+.-]*:\S+$/i.test(q) || (/^[^\s/?#]+\.[a-z]{2,}([/:?#]\S*)?$/i.test(q)) || /^localhost(:\d+)?(\/\S*)?$/i.test(q);

function openCmd(m) {
  cmdMode = m === 'edit' && state.active == null ? 'new' : m;
  const box = $('#cmd');
  box.classList.toggle('private-mode', cmdMode === 'private');
  $('.cmd-mode', box).textContent = { edit: 'this tab', new: 'new tab', private: 'private', tabs: 'tabs', history: 'history' }[cmdMode] || '';
  const input = $('#cmd-input');
  const active = state.tabs.find((t) => t.active);
  input.value = cmdMode === 'edit' && active ? active.url : '';
  input.placeholder = cmdMode === 'tabs' ? 'Find an open tab' : cmdMode === 'history' ? 'Search history' : 'Search or enter address';
  hist = [];
  if (cmdMode === 'history') send({ t: 'recent' });
  reveal(box);
  input.focus();
  input.select();
  updateCmd();
}

function cmdQuery() {
  return $('#cmd-input').value.trim();
}

const CMD_ACTIONS = [
  { title: 'Bookmark this page', sub: 'Ctrl+D', icon: 'star', run: () => send({ t: 'cmd', name: 'bookmark' }) },
  { title: 'Toggle Reader mode', sub: 'F9', icon: 'book', run: () => send({ t: 'cmd', name: 'reader' }) },
  { title: 'Capture page screenshot', sub: 'Ctrl+Shift+X', icon: 'camera', run: () => send({ t: 'cmd', name: 'screenshot' }) },
  { title: 'Open Downloads', sub: 'Ctrl+J', icon: 'down', run: () => send({ t: 'cmd', name: 'downloads' }) },
  { title: 'Open Passwords', sub: 'Ctrl+Shift+L', icon: 'key', run: () => send({ t: 'cmd', name: 'passwords' }) },
  { title: 'Open Bookmarks', sub: 'Saved sites', icon: 'star', run: () => openBookmarks() },
  { title: 'Toggle sidebar / top tabs', sub: 'Ctrl+Shift+S', icon: 'layout', run: () => send({ t: 'cmd', name: 'layout' }) },
  { title: 'Picture-in-picture video', sub: 'Ctrl+Shift+P', icon: 'pip', run: () => send({ t: 'cmd', name: 'pip' }) },
  { title: 'Switch to Dark theme', sub: 'Appearance', icon: 'gear', run: () => send({ t: 'set', key: 'theme', value: 'dark' }) },
  { title: 'Switch to Light theme', sub: 'Appearance', icon: 'gear', run: () => send({ t: 'set', key: 'theme', value: 'light' }) },
  { title: 'Open DevTools', sub: 'F12', icon: 'gear', run: () => send({ t: 'cmd', name: 'devtools' }) },
];

function updateCmd() {
  const q = cmdQuery();
  const ql = q.toLowerCase();
  const items = [];
  if (q.startsWith('>')) {
    const aq = ql.slice(1).trim();
    for (const a of CMD_ACTIONS) {
      if (!aq || a.title.toLowerCase().includes(aq) || a.sub.toLowerCase().includes(aq)) {
        items.push({ kind: 'action', icon: a.icon, title: a.title, sub: a.sub, key: 'Run', run: a.run });
      }
    }
    cmdItems = items;
    cmdSel = 0;
    return drawCmd();
  }
  if (q && cmdMode !== 'tabs' && cmdMode !== 'history') {
    const url = looksLikeUrl(q);
    items.push({ kind: 'go', icon: url ? 'globe' : 'search', title: url ? q : `Search for “${q}”`, sub: url ? '' : state.settings.engine, key: cmdMode === 'edit' ? 'Enter' : 'Open' });
  }
  if (cmdMode !== 'history') {
    const tabs = state.tabs.filter((t) => !t.active || cmdMode === 'tabs').filter((t) => !ql || (t.title || '').toLowerCase().includes(ql) || (t.url || '').toLowerCase().includes(ql));
    for (const t of tabs.slice(0, cmdMode === 'tabs' ? 50 : 4)) items.push({ kind: 'tab', id: t.id, icon: 'switch', title: t.title || t.url, sub: t.url, key: 'Switch to tab' });
  }
  const found = cmdMode === 'history' && !q ? hist : hist.filter((h) => !ql || h.url.toLowerCase().includes(ql) || (h.title || '').toLowerCase().includes(ql));
  for (const h of found) {
    if (items.some((i) => i.sub === h.url)) continue;
    items.push({ kind: 'url', url: h.url, icon: 'clock', title: h.title || h.url, sub: h.url, key: 'Open' });
  }
  cmdItems = items.slice(0, 40);
  cmdSel = Math.min(cmdSel, Math.max(0, cmdItems.length - 1));
  if (q && cmdItems.length && cmdItems[0].kind === 'go') cmdSel = 0;
  drawCmd();
}

function drawCmd() {
  $('#cmd-list').innerHTML = cmdItems.map((it, i) =>
    `<li data-i="${i}" class="${i === cmdSel ? 'sel' : ''}" style="--i:${i}">${svg(it.icon)}<span class="t">${esc(it.title)}</span><span class="u">${esc(it.sub || '')}</span><span class="k">${esc(it.key)}</span></li>`
  ).join('');
  const sel = $('#cmd-list .sel');
  if (sel) sel.scrollIntoView({ block: 'nearest' });
}

function moveSel(d) {
  if (!cmdItems.length) return;
  cmdSel = (cmdSel + d + cmdItems.length) % cmdItems.length;
  for (const li of $$('#cmd-list li')) li.classList.toggle('sel', Number(li.dataset.i) === cmdSel);
  $('#cmd-list .sel')?.scrollIntoView({ block: 'nearest' });
}

function runItem(it, newTab) {
  if (!it) return;
  const m = newTab ? (cmdMode === 'private' ? 'private' : 'new') : cmdMode === 'tabs' || cmdMode === 'history' ? 'new' : cmdMode;
  closeOverlay();
  if (it.kind === 'action') it.run();
  else if (it.kind === 'tab') send({ t: 'switch', id: it.id });
  else if (it.kind === 'url') send({ t: 'nav', input: it.url, mode: m === 'edit' ? 'edit' : m });
  else send({ t: 'nav', input: cmdQuery(), mode: m });
}

$('#cmd-input').addEventListener('input', () => {
  cmdSel = 0;
  updateCmd();
  const q = cmdQuery();
  if (q.length >= 1 && cmdMode !== 'tabs') send({ t: 'complete', q, seq: ++completeSeq });
});

$('#cmd-input').addEventListener('keydown', (e) => {
  if (e.key === 'ArrowDown') { e.preventDefault(); moveSel(1); }
  else if (e.key === 'ArrowUp') { e.preventDefault(); moveSel(-1); }
  else if (e.key === 'Enter') {
    e.preventDefault();
    const it = cmdItems[cmdSel] || (cmdQuery() ? { kind: 'go' } : null);
    if (it) runItem(it, e.altKey);
  } else if (e.key === 'Escape') { e.preventDefault(); closeOverlay(); }
});

$('#cmd-list').addEventListener('pointerdown', (e) => {
  const li = e.target.closest('li');
  if (li) { e.preventDefault(); runItem(cmdItems[Number(li.dataset.i)], e.button === 1); }
});

$('#cmd').addEventListener('pointerdown', (e) => { if (e.target.id === 'cmd') closeOverlay(); });
$('#settings').addEventListener('pointerdown', (e) => { if (e.target.id === 'settings') closeOverlay(); });
$('#menu').addEventListener('pointerdown', (e) => { if (e.target.id === 'menu') closeOverlay(); });
$('#passwords').addEventListener('pointerdown', (e) => { if (e.target.id === 'passwords') closeOverlay(); });
$('#downloads').addEventListener('pointerdown', (e) => { if (e.target.id === 'downloads') closeOverlay(); });
$('#bookmarks').addEventListener('pointerdown', (e) => { if (e.target.id === 'bookmarks') closeOverlay(); });

function openMenu() {
  const { id, x, y } = pending || {};
  pending = null;
  const t = state.tabs.find((t) => t.id === id);
  if (!t) return closeOverlay();
  const ws = (state.settings.workspaces || ['Personal', 'Work', 'Dev']).filter((w) => w !== (t.workspace || 'Personal'));
  const items = [
    { label: t.pinned ? 'Unpin' : 'Pin', icon: 'pin', run: () => send({ t: 'pin', id }) },
    { label: 'Duplicate', icon: 'copy', run: () => { send({ t: 'switch', id }); send({ t: 'cmd', name: 'duplicate' }); } },
    { label: t.muted ? 'Unmute' : 'Mute', icon: t.muted ? 'audio' : 'muted', run: () => send({ t: 'mute', id }) },
    { label: 'Copy address', icon: 'globe', run: () => navigator.clipboard.writeText(t.url).then(() => toast('Address copied'), () => toast('Could not copy address')) },
    { label: 'Capture screenshot', icon: 'camera', run: () => { send({ t: 'switch', id }); send({ t: 'cmd', name: 'screenshot' }); } },
    ...ws.map((w) => ({ label: `Move to ${w}`, icon: 'switch', run: () => send({ t: 'workspace', op: 'moveTab', id, name: w }) })),
    { sep: true },
    { label: 'Close', icon: 'x', run: () => send({ t: 'close', id }) },
  ];
  const box = $('#menu .menu-box');
  box.innerHTML = items.map((it, i) => it.sep ? '<li class="sep"></li>' : `<li data-i="${i}">${svg(it.icon)}<span>${esc(it.label)}</span></li>`).join('');
  box.onclick = (e) => {
    const li = e.target.closest('li[data-i]');
    if (!li) return;
    const it = items[Number(li.dataset.i)];
    closeOverlay();
    it.run();
  };
  box.style.left = `${Math.min(x, innerWidth - 220)}px`;
  box.style.top = `${Math.min(y, innerHeight - 220)}px`;
  reveal($('#menu'));
}

for (const area of [$('#tabs'), $('#pinned')]) {
  area.addEventListener('pointerdown', onTabPointer);
  area.addEventListener('auxclick', (e) => e.preventDefault());
  area.addEventListener('contextmenu', (e) => {
    e.preventDefault();
    const el = e.target.closest('[data-id]');
    if (!el) return;
    pending = { id: Number(el.dataset.id), x: e.clientX, y: e.clientY };
    send({ t: 'overlay', what: 'menu' });
  });
}

$('#workspaces')?.addEventListener('click', (e) => {
  const b = e.target.closest('[data-ws]');
  if (b) send({ t: 'workspace', op: 'switch', name: b.dataset.ws });
});

let tipTimer = 0;
let tipId = 0;
function hideTip() {
  clearTimeout(tipTimer);
  tipId = 0;
  const tip = $('#tab-tip');
  if (tip) tip.hidden = true;
}

function showTip(el) {
  const id = Number(el.dataset.id);
  const t = state.tabs.find((x) => x.id === id);
  const tip = $('#tab-tip');
  if (!t || !tip || dragging || overlay) return;
  const life = { live: 'Live', suspended: 'Suspended (RAM saved)', slept: 'Slept (unloaded)', cold: 'Cold' }[t.life] || t.life;
  const extras = [];
  if (t.blocked) extras.push(`${t.blocked} blocked`);
  if (t.zoom && Math.abs(t.zoom - 1) > 0.01) extras.push(`${Math.round(t.zoom * 100)}%`);
  if (t.scroll > 0.02) extras.push(`${Math.round(t.scroll * 100)}% read`);
  if (t.private) extras.push('Private');
  tip.innerHTML = `<div class="tip-title">${esc(t.title || t.url || 'New tab')}</div>` +
    (t.url ? `<div class="tip-url">${esc(t.url)}</div>` : '') +
    `<div class="tip-meta"><span><i class="tip-dot ${esc(t.life)}"></i>${esc(life)}</span>${extras.map((x) => `<span>· ${esc(x)}</span>`).join('')}</div>`;
  const r = el.getBoundingClientRect();
  const horiz = app.classList.contains('horizontal');
  tip.style.left = `${Math.min(horiz ? r.left : r.right + 8, innerWidth - 260)}px`;
  tip.style.top = `${Math.min(horiz ? r.bottom + 8 : r.top, innerHeight - 100)}px`;
  tip.hidden = false;
}

for (const area of [$('#tabs'), $('#pinned')]) {
  area.addEventListener('pointerover', (e) => {
    const el = e.target.closest('[data-id]');
    if (!el) return;
    const id = Number(el.dataset.id);
    if (id === tipId) return;
    clearTimeout(tipTimer);
    tipId = id;
    tipTimer = setTimeout(() => showTip(el), 260);
  });
  area.addEventListener('pointerout', (e) => {
    const rel = e.relatedTarget?.closest?.('[data-id]');
    if (!rel || Number(rel.dataset.id) !== tipId) hideTip();
  });
  area.addEventListener('pointerdown', hideTip);
}

function fmtBytes(n) {
  if (!n) return '0 B';
  if (n < 1024) return `${n} B`;
  if (n < 1048576) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / 1048576).toFixed(1)} MB`;
}

function renderDownloads() {
  const list = $('#dl-list');
  const empty = $('#dl-empty');
  if (!list || !empty) return;
  const items = state.downloads || [];
  empty.hidden = items.length > 0;
  list.innerHTML = items.map((d) => {
    const pct = d.total > 0 ? Math.min(100, Math.round((d.received / d.total) * 100)) : 0;
    const size = d.total > 0 ? `${fmtBytes(d.received)} / ${fmtBytes(d.total)} (${pct}%)` : fmtBytes(d.received);
    const active = d.state === 'in_progress' || d.state === 'paused';
    const acts = d.state === 'in_progress'
      ? `<button class="ib" data-dl="pause" title="Pause">${svg('pause')}</button><button class="ib" data-dl="cancel" title="Cancel">${svg('x')}</button>`
      : d.state === 'paused'
        ? `<button class="ib" data-dl="resume" title="Resume">${svg('play')}</button><button class="ib" data-dl="cancel" title="Cancel">${svg('x')}</button>`
        : d.state === 'completed'
          ? `<button class="ib" data-dl="open" title="Open file">${svg('switch')}</button><button class="ib" data-dl="folder" title="Show in folder">${svg('folder')}</button>`
          : '';
    return `<li class="dl-row" data-id="${d.id}"><div class="dl-info"><div class="dl-name">${esc(d.filename)}</div>` +
      `<div class="dl-sub"><span>${esc(d.state.replace('_', ' '))}</span><span>${esc(size)}</span></div>` +
      (active ? `<div class="dl-bar"><i style="width:${pct}%"></i></div>` : '') +
      `</div><div class="dl-acts">${acts}</div></li>`;
  }).join('');
}

$('#dl-list')?.addEventListener('click', (e) => {
  const b = e.target.closest('[data-dl]');
  const row = e.target.closest('.dl-row');
  if (b && row) send({ t: 'dl', op: b.dataset.dl, id: Number(row.dataset.id) });
});
$('#dl-clear')?.addEventListener('click', () => send({ t: 'dl', op: 'clear', id: 0 }));
$('#downloads [data-close]')?.addEventListener('click', closeOverlay);


const pw = { items: [], bw: { state: 'out' }, q: '', connect: false, server: 'bitwarden.com', provider: null, bwKey: '', timers: new Map(), animate: false };
const PROVIDERS = { 0: 'Authenticator app', 1: 'Email', 3: 'YubiKey' };
const SOURCE = { pc: 'This PC', bitwarden: 'Bitwarden', org: 'Organization' };
const MASK = '••••••••••';

function openPasswords() {
  pw.q = '';
  pw.animate = true;
  $('#pw-search').value = '';
  $('#pw-form').hidden = true;
  renderPasswords();
  reveal($('#passwords'));
  send({ t: 'pw', op: 'list' });
  $('#pw-search').focus();
}

function onPw(m) {
  if (m.op === 'list') {
    pw.items = m.items || [];
    pw.bw = m.bw || { state: 'out' };
    if (pw.bw.state !== 'out') pw.connect = false;
    renderPasswords();
  } else if (m.op === 'secret') {
    showSecret(m.id, m.password);
  } else if (m.op === 'importing') {
    toast('Importing passwords');
  } else if (m.op === 'imported') {
    const from = m.format && m.format !== 'CSV' ? ` from a ${m.format} export` : '';
    const skipped = m.skipped ? `, ${m.skipped} skipped` : '';
    toast(`Imported ${m.saved} passwords${from}${skipped}. The file still holds them in plain text.`, [
      { label: 'Delete file', primary: true, run: () => send({ t: 'pw', op: 'shred' }) },
      { label: 'Keep', run: () => {} },
    ], 0);
  }
}

function ago(t) {
  const s = Math.max(0, Date.now() / 1000 - t);
  if (s < 60) return 'synced just now';
  if (s < 3600) return `synced ${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `synced ${Math.floor(s / 3600)} h ago`;
  return `synced ${Math.floor(s / 86400)} d ago`;
}

function renderPasswords() {
  renderBw();
  for (const t of pw.timers.values()) clearTimeout(t);
  pw.timers.clear();
  const q = pw.q.toLowerCase();
  const items = pw.items.filter((i) => !q || [i.host, i.username, i.name, i.origin].some((v) => (v || '').toLowerCase().includes(q)));
  $('#pw-list').innerHTML = items.map((it, n) => {
    const local = it.source === 'pc';
    const edit = local ? `<button class="ib" data-act="edit" title="Edit">${svg('edit')}</button><button class="ib" data-act="delete" title="Delete">${svg('trash')}</button>` : '';
    return `<li class="pw-row" data-id="${esc(it.id)}"${pw.animate ? ` style="--i:${n}"` : ' style="animation:none"'}>${favHtml({ host: it.host, title: it.host })}` +
      `<div class="pw-who"><span class="pw-host">${esc(it.host)}</span><span class="pw-user">${esc(it.username || it.name || '')}</span></div>` +
      `<span class="pw-src ${it.source}">${SOURCE[it.source] || ''}</span><span class="pw-pass">${MASK}</span>` +
      `<div class="pw-acts"><button class="ib" data-act="reveal" title="Show password">${svg('eye')}</button>` +
      `<button class="ib" data-act="user" title="Copy username">${svg('user')}</button>` +
      `<button class="ib" data-act="copy" title="Copy password">${svg('copy')}</button>${edit}</div></li>`;
  }).join('');
  pw.animate = false;
  $('#pw-empty').hidden = pw.items.length > 0;
}

function hideSecret(row, id) {
  const el = $('.pw-pass', row);
  el.textContent = MASK;
  el.classList.remove('shown');
  $('[data-act="reveal"] use', row).setAttribute('href', '#i-eye');
  clearTimeout(pw.timers.get(id));
  pw.timers.delete(id);
}

function showSecret(id, password) {
  const row = $(`.pw-row[data-id="${CSS.escape(id)}"]`);
  if (!row || overlay !== 'passwords') return;
  const el = $('.pw-pass', row);
  el.textContent = password;
  el.classList.add('shown');
  $('[data-act="reveal"] use', row).setAttribute('href', '#i-eye-off');
  clearTimeout(pw.timers.get(id));
  pw.timers.set(id, setTimeout(() => hideSecret(row, id), 20000));
}

function maskAll() {
  for (const row of $$('.pw-row')) hideSecret(row, row.dataset.id);
  for (const i of $$('#passwords input[type=password]')) i.value = '';
}

function formField(name) {
  return $('#pw-form').elements.namedItem(name);
}

function editLogin(it) {
  const f = $('#pw-form');
  f.hidden = false;
  f.dataset.was = it ? it.id : '';
  formField('origin').value = it ? it.origin : '';
  formField('username').value = it ? it.username : '';
  formField('password').value = '';
  formField('password').placeholder = it ? 'New password (leave empty to keep it)' : 'Password';
  formField('note').value = it ? it.note || '' : '';
  (it ? formField('password') : formField('origin')).focus();
}

$('#pw-list').addEventListener('click', (e) => {
  const b = e.target.closest('[data-act]');
  const row = e.target.closest('.pw-row');
  if (!b || !row) return;
  const id = row.dataset.id;
  switch (b.dataset.act) {
    case 'reveal':
      if ($('.pw-pass', row).classList.contains('shown')) hideSecret(row, id);
      else send({ t: 'pw', op: 'reveal', id });
      break;
    case 'user':
      send({ t: 'pw', op: 'copy', what: 'username', id });
      break;
    case 'copy':
      send({ t: 'pw', op: 'copy', what: 'password', id });
      break;
    case 'edit':
      editLogin(pw.items.find((i) => i.id === id));
      break;
    case 'delete':
      if (!b.classList.contains('confirm')) {
        b.classList.add('confirm');
        b.title = 'Click again to delete';
        setTimeout(() => { b.classList.remove('confirm'); b.title = 'Delete'; }, 3000);
        return;
      }
      send({ t: 'pw', op: 'delete', id });
      break;
  }
});

$('#pw-form').addEventListener('submit', (e) => {
  e.preventDefault();
  const f = e.target;
  let origin = formField('origin').value.trim();
  if (origin && !/^[a-z]+:\/\//i.test(origin)) origin = `https://${origin}`;
  send({
    t: 'pw', op: 'save', was: f.dataset.was || '', origin,
    username: formField('username').value.trim(),
    password: formField('password').value,
    note: formField('note').value,
  });
  formField('password').value = '';
  f.hidden = true;
});
$('#pw-form [data-cancel]').onclick = () => {
  formField('password').value = '';
  $('#pw-form').hidden = true;
};
$('#pw-add').onclick = () => editLogin(null);
$('#pw-gen')?.addEventListener('click', () => {
  const chars = 'ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%^&*-_';
  const buf = new Uint32Array(18);
  crypto.getRandomValues(buf);
  const pass = [...buf].map((n) => chars[n % chars.length]).join('');
  const field = formField('password');
  field.value = pass;
  field.type = 'text';
  toast('Generated strong 18-character password');
});
$('#pw-import').onclick = () => send({ t: 'pw', op: 'import' });
$('#pw-export').onclick = () => toast('The exported file holds your passwords in plain text.', [
  { label: 'Export', primary: true, run: () => send({ t: 'pw', op: 'export' }) },
  { label: 'Cancel', run: () => {} },
], 0);
$('#pw-search').addEventListener('input', (e) => {
  pw.q = e.target.value.trim();
  renderPasswords();
});

function bwMeta(b) {
  if (b.state === 'open') {
    const failed = b.failed ? ` · ${b.failed} could not be read` : '';
    return `${b.email} · ${b.count} logins · ${b.synced ? ago(b.synced) : 'not synced yet'}${failed}`;
  }
  if (b.state === 'locked') return `${b.email} · locked`;
  if (b.state === 'out') return 'Use the logins in your Bitwarden vault on any site.';
  return b.email || '';
}

function bwHead(actions = '') {
  return `<div class="bw-head"><span class="bw-mark">${svg('lock')}</span><div><b>Bitwarden</b><span class="bw-meta"></span></div>${actions}</div>`;
}

function bwHtml(b) {
  const step = b.step || {};
  if (b.state === 'busy') {
    return bwHead() + `<div class="bw-body"><div class="bw-busy"><span class="spin"></span>${esc(b.busy)}</div></div>`;
  }
  if (b.state === 'open') {
    return bwHead(`<button class="ib" data-bw="sync" title="Sync now">${svg('sync')}</button>` +
      `<button class="ib" data-bw="lock" title="Lock">${svg('lock')}</button><button class="btn" data-bw="signout">Sign out</button>`);
  }
  if (b.state === 'locked') {
    const unlock = b.hello
      ? '<button class="btn accent" data-bw="hello">Unlock with Windows Hello</button>'
      : '<input class="field" id="bw-pass" type="password" placeholder="Master password"><button class="btn accent" data-bw="unlock">Unlock</button>';
    return bwHead('<button class="btn" data-bw="signout">Sign out</button>') + `<div class="bw-body"><div class="bw-row">${unlock}</div></div>`;
  }
  if (b.state === 'step' && step.kind === 'device') {
    return bwHead() + `<div class="bw-body"><p class="note">Bitwarden emailed you a code to confirm this new device.</p>` +
      `<div class="bw-row"><input class="field code" id="bw-code" inputmode="numeric" autocomplete="one-time-code" placeholder="Code">` +
      `<button class="btn accent" data-bw="device">Verify</button><button class="btn" data-bw="cancel">Cancel</button></div></div>`;
  }
  if (b.state === 'step') {
    const providers = (step.providers || []).filter((p) => p in PROVIDERS);
    if (!providers.length) {
      return bwHead() + `<div class="bw-body"><p class="note">This account only allows two-step login methods PS Browser does not support yet, such as Duo or a security key. Add an authenticator app or email in your Bitwarden settings to sign in here.</p>` +
        `<div class="bw-row"><button class="btn" data-bw="cancel">Back</button></div></div>`;
    }
    const sel = providers.includes(pw.provider) ? pw.provider : providers[0];
    const seg = providers.length > 1
      ? `<div class="seg" data-provider>${providers.map((p) => `<button data-v="${p}" class="${p === sel ? 'on' : ''}">${PROVIDERS[p]}</button>`).join('')}</div>`
      : '';
    const say = { 0: 'Enter the 6-digit code from your authenticator app.', 1: 'Enter the code Bitwarden emailed you.', 3: 'Touch your YubiKey to type its code.' }[sel];
    const email = sel === 1 ? '<button class="btn" data-bw="email">Send code</button>' : '';
    const cls = sel === 3 ? 'field' : 'field code';
    return bwHead() + `<div class="bw-body">${seg}<p class="note">${say}</p><div class="bw-row">` +
      `<input class="${cls}" id="bw-code" autocomplete="one-time-code" placeholder="Code">` +
      `<button class="btn accent" data-bw="code" data-provider-id="${sel}">Verify</button>${email}<button class="btn" data-bw="cancel">Cancel</button></div></div>`;
  }
  if (!pw.connect) return bwHead('<button class="btn accent" data-bw="connect">Connect</button>');
  const servers = [['bitwarden.com', 'bitwarden.com'], ['bitwarden.eu', 'bitwarden.eu'], ['self', 'Self-hosted']];
  return bwHead() + `<div class="bw-body">` +
    `<div class="seg" data-server>${servers.map(([v, l]) => `<button data-v="${v}" class="${v === pw.server ? 'on' : ''}">${l}</button>`).join('')}</div>` +
    (pw.server === 'self' ? '<input class="field" id="bw-url" placeholder="https://vault.example.com" spellcheck="false">' : '') +
    '<input class="field" id="bw-email" type="email" placeholder="Email" spellcheck="false">' +
    '<input class="field" id="bw-pass" type="password" placeholder="Master password">' +
    '<div class="bw-row"><button class="btn accent" data-bw="signin">Sign in</button><button class="btn" data-bw="close">Cancel</button></div>' +
    '<p class="note">Your master password stays on this PC. PS Browser derives your keys here, the same way the Bitwarden apps do, and keeps your vault in memory only while it is unlocked. Two-step login with an authenticator app, email or YubiKey works. Duo and security keys are not supported yet.</p></div>';
}

function renderBw() {
  const b = pw.bw;
  const step = b.step || {};
  const key = [b.state, b.busy, step.kind, (step.providers || []).join(), pw.connect, pw.server, pw.provider, b.hello, b.email].join('|');
  const box = $('#bw');
  if (key !== pw.bwKey) {
    pw.bwKey = key;
    const keep = new Map($$('input', box).map((i) => [i.id, i.value]));
    box.innerHTML = bwHtml(b) + '<div class="bw-err" hidden></div>';
    for (const i of $$('input', box)) if (keep.has(i.id)) i.value = keep.get(i.id);
    const first = $$('input', box).find((i) => !i.value);
    if (first && overlay === 'passwords') first.focus();
  }
  $('.bw-meta', box).textContent = bwMeta(b);
  const err = $('.bw-err', box);
  err.textContent = b.error || '';
  err.hidden = !b.error;
}

$('#bw').addEventListener('click', (e) => {
  const server = e.target.closest('[data-server] button');
  if (server) {
    pw.server = server.dataset.v;
    return renderBw();
  }
  const provider = e.target.closest('[data-provider] button');
  if (provider) {
    pw.provider = Number(provider.dataset.v);
    return renderBw();
  }
  const b = e.target.closest('[data-bw]');
  if (!b) return;
  const val = (id) => ($(`#${id}`)?.value || '').trim();
  const pass = $('#bw-pass');
  switch (b.dataset.bw) {
    case 'connect': pw.connect = true; renderBw(); break;
    case 'close': pw.connect = false; renderBw(); break;
    case 'signin': {
      const host = pw.server === 'self' ? val('bw-url') : pw.server;
      if (!host || !val('bw-email') || !pass.value) return toast('Enter the server, your email and master password');
      send({ t: 'pw', op: 'bw-signin', server: host, email: val('bw-email'), password: pass.value });
      pass.value = '';
      break;
    }
    case 'code':
      send({ t: 'pw', op: 'bw-code', provider: Number(b.dataset.providerId), code: val('bw-code') });
      break;
    case 'device':
      send({ t: 'pw', op: 'bw-code', code: val('bw-code') });
      break;
    case 'email': send({ t: 'pw', op: 'bw-email' }); break;
    case 'cancel': pw.provider = null; send({ t: 'pw', op: 'bw-cancel' }); break;
    case 'unlock':
      if (!pass.value) return;
      send({ t: 'pw', op: 'bw-unlock', password: pass.value });
      pass.value = '';
      break;
    case 'hello': send({ t: 'pw', op: 'bw-unlock' }); break;
    case 'sync': send({ t: 'pw', op: 'bw-sync' }); break;
    case 'lock': send({ t: 'pw', op: 'bw-lock' }); break;
    case 'signout': pw.connect = false; send({ t: 'pw', op: 'bw-signout' }); break;
  }
});

$('#bw').addEventListener('keydown', (e) => {
  if (e.key !== 'Enter' || e.target.tagName !== 'INPUT') return;
  e.preventDefault();
  $('#bw .btn.accent[data-bw]')?.click();
});


let toastTimer = 0;
function toast(text, actions = [], ms = 3000) {
  const box = $('#toasts');
  box.textContent = '';
  const el = document.createElement('div');
  el.className = 'toast';
  el.append(text);
  for (const a of actions) {
    const b = document.createElement('button');
    b.textContent = a.label;
    if (a.primary) b.className = 'primary';
    b.onclick = () => { dismiss(el); a.run(); };
    el.append(b);
  }
  box.append(el);
  clearTimeout(toastTimer);
  if (ms) toastTimer = setTimeout(() => dismiss(el), ms);
}

function dismiss(el) {
  el.classList.add('out');
  setTimeout(() => el.remove(), 160);
}


document.addEventListener('pointerdown', (e) => {
  if (e.button !== 0) return;
  const edge = e.target.closest('.edge');
  if (edge) {
    e.preventDefault();
    return send({ t: 'win', op: 'resize', edge: edge.dataset.edge });
  }
  if (e.target.closest('button, input, #omni, .tab, .pin, .overlay')) return;
  if (e.target.closest('.drag, #tabs-area, #foot')) {
    if (e.detail === 2) return send({ t: 'win', op: 'max' });
    send({ t: 'win', op: 'drag' });
  }
});

for (const b of $$('[data-win]')) b.addEventListener('click', () => send({ t: 'win', op: b.dataset.win }));

$('#back').onclick = () => send({ t: 'cmd', name: 'back' });
$('#fwd').onclick = () => send({ t: 'cmd', name: 'forward' });
$('#reload').onclick = () => send({ t: 'cmd', name: state.nav && state.nav.loading ? 'stop' : 'reload' });
$('#fold').onclick = () => send({ t: 'cmd', name: 'fold' });
$('#newtab').onclick = () => send({ t: 'cmd', name: 'new' });
$('#settings-btn').onclick = () => send({ t: 'cmd', name: 'settings' });
$('#private-btn').onclick = () => send({ t: 'cmd', name: 'private' });
$('#layout-btn').onclick = () => send({ t: 'cmd', name: 'layout' });
$('#update-pill').onclick = () => send({ t: 'update', op: 'restart' });
$('#shield').onclick = (e) => { e.stopPropagation(); send({ t: 'pause' }); };
$('#omni').addEventListener('click', () => send({ t: 'cmd', name: 'edit' }));
$('#omni').addEventListener('keydown', (e) => { if (e.key === 'Enter') send({ t: 'cmd', name: 'edit' }); });


$('#settings').addEventListener('click', (e) => {
  const seg = e.target.closest('.seg button');
  if (seg) {
    const parent = seg.parentElement;
    if (parent.dataset.act === 'layout') {
      if (seg.dataset.v !== state.settings.layout) send({ t: 'cmd', name: 'layout' });
      return;
    }
    const key = parent.dataset.set;
    const num = Number(seg.dataset.v);
    const value = Number.isNaN(num) ? seg.dataset.v : num;
    state.settings[key] = value;
    renderSettings();
    send({ t: 'set', key, value });
    return;
  }
  const tg = e.target.closest('.toggle');
  if (tg) {
    const key = tg.dataset.set;
    state.settings[key] = !state.settings[key];
    renderSettings();
    send({ t: 'set', key, value: state.settings[key] });
    return;
  }
  const un = e.target.closest('[data-unpause]');
  if (un) return send({ t: 'set', key: 'unpause', value: un.dataset.unpause });
  const nv = e.target.closest('[data-unnever]');
  if (nv) return send({ t: 'set', key: 'unnever', value: nv.dataset.unnever });
  const cp = e.target.closest('[data-clear-perm]');
  if (cp) return send({ t: 'set', key: 'clearPermission', value: { origin: cp.dataset.clearPerm, kind: cp.dataset.permKind } });
  if (e.target.closest('[data-close]')) return closeOverlay();
});

$('#check-updates').onclick = () => send({ t: 'update', op: state.app.updateReady ? 'restart' : 'check' });
$('#install-btn').onclick = () => send({ t: 'install' });
$('#default-btn').onclick = () => send({ t: 'default' });
$('#clear-history').onclick = () => send({ t: 'clearHistory' });
$('#repo-btn').onclick = () => { closeOverlay(); send({ t: 'open', url: state.app.repo }); };
$('#open-passwords').onclick = () => send({ t: 'cmd', name: 'passwords' });
$('#pw-btn').onclick = () => send({ t: 'cmd', name: 'passwords' });
$('#dl-btn').onclick = () => send({ t: 'cmd', name: 'downloads' });
$('#shot-btn').onclick = () => send({ t: 'cmd', name: 'screenshot' });
$('#bm-btn')?.addEventListener('click', (e) => { e.stopPropagation(); send({ t: 'cmd', name: 'bookmark' }); });
$('#reader-btn')?.addEventListener('click', (e) => { e.stopPropagation(); send({ t: 'cmd', name: 'reader' }); });
$('#bm-open-btn')?.addEventListener('click', () => openBookmarks());

function openBookmarks() {
  send({ t: 'cmd', name: 'bookmarks' });
}

function renderBookmarks() {
  const list = $('#bm-list');
  const empty = $('#bm-empty');
  if (!list || !empty) return;
  const items = state.settings.bookmarks || [];
  empty.hidden = items.length > 0;
  list.innerHTML = items.map((b, i) => {
    const h = hostFromUrl(b.url);
    return `<li class="bm-row" data-bm-i="${i}">${favHtml({ host: h, title: b.title })}` +
      `<div class="bm-info"><span class="bm-ttl">${esc(b.title || h)}</span><span class="bm-url">${esc(b.url)}</span></div>` +
      `<button class="ib" data-bm-del="${esc(b.url)}" title="Remove">${svg('trash')}</button></li>`;
  }).join('');
}

$('#bm-list')?.addEventListener('click', (e) => {
  const del = e.target.closest('[data-bm-del]');
  if (del) {
    e.stopPropagation();
    return send({ t: 'bookmark', op: 'remove', url: del.dataset.bmDel });
  }
  const row = e.target.closest('[data-bm-i]');
  if (row) {
    const b = (state.settings.bookmarks || [])[Number(row.dataset.bmI)];
    if (b) {
      closeOverlay();
      send({ t: 'nav', input: b.url, mode: 'new' });
    }
  }
});

let notesTimer = 0;
$('#sd-notes')?.addEventListener('input', (e) => {
  const val = e.target.value;
  state.settings.notes = val;
  clearTimeout(notesTimer);
  notesTimer = setTimeout(() => send({ t: 'set', key: 'notes', value: val }), 350);
});

function updateClock() {
  const clk = $('#sd-clock');
  const grt = $('#sd-greet');
  if (!clk || !grt) return;
  const d = new Date();
  clk.textContent = d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', hour12: false });
  const h = d.getHours();
  grt.textContent = (h < 12 ? 'Good morning' : h < 18 ? 'Good afternoon' : 'Good evening') + ' — PS Browser';
}
updateClock();
setInterval(updateClock, 15000);
$('#sd-form')?.addEventListener('submit', (e) => {
  e.preventDefault();
  const q = $('#sd-input').value.trim();
  if (!q) return;
  $('#sd-input').value = '';
  send({ t: 'nav', input: q, mode: 'new' });
});

let sdEditIndex = -1;
function hostFromUrl(u) {
  try { return new URL(u).hostname; } catch { return ''; }
}

function renderSpeedDial() {
  const eng = $('#sd-engine');
  if (eng) eng.textContent = state.settings.engine || 'google';
  const st = state.stats || {};
  if ($('#st-blocked')) $('#st-blocked').textContent = st.blocked || 0;
  if ($('#st-cleaned')) $('#st-cleaned').textContent = st.cleaned || 0;
  if ($('#st-https')) $('#st-https').textContent = st.https || 0;
  const notesEl = $('#sd-notes');
  if (notesEl && document.activeElement !== notesEl) {
    notesEl.value = state.settings.notes || '';
  }
  const grid = $('#sd-grid');
  if (!grid) return;
  const list = (state.settings.shortcuts || []).slice(0, 6);
  grid.innerHTML = list.map((sc, i) => {
    const h = hostFromUrl(sc.url);
    const ch = (sc.name || h || '?')[0].toUpperCase();
    const fav = h ? `https://www.google.com/s2/favicons?domain=${encodeURIComponent(h)}&sz=64` : '';
    const ico = fav
      ? `<span class="sd-ico"><img src="${esc(fav)}" alt="" data-fallback="${esc(ch)}"></span>`
      : `<span class="sd-ico fallback">${esc(ch)}</span>`;
    return `<div class="sd-tile" role="button" tabindex="0" data-sd-i="${i}">${ico}<button class="sd-edit" data-sd-edit="${i}" title="Edit">${svg('edit')}</button><span>${esc(sc.name || h)}</span></div>`;
  }).join('') + (list.length < 6 ? `<button class="sd-tile sd-add" id="sd-add-btn"><span class="sd-ico">${svg('plus')}</span><span>Add</span></button>` : '');

  for (const img of $$('img[data-fallback]', grid)) {
    img.addEventListener('error', () => {
      const p = img.parentElement;
      if (p) {
        p.classList.add('fallback');
        p.textContent = img.dataset.fallback || '?';
      }
    });
  }
}

function openSdModal(index) {
  const list = state.settings.shortcuts || [];
  if (index < 0 && list.length >= 6) return toast('Maximum 6 shortcuts allowed');
  sdEditIndex = index;
  const sc = index >= 0 ? list[index] : null;
  $('#sd-modal-title').textContent = sc ? 'Edit shortcut' : 'Add shortcut';
  $('#sd-name').value = sc ? sc.name : '';
  $('#sd-url').value = sc ? sc.url : '';
  $('#sd-delete').hidden = !sc;
  $('#sd-modal').hidden = false;
  $('#sd-name').focus();
}

$('#sd-grid')?.addEventListener('click', (e) => {
  const edit = e.target.closest('[data-sd-edit]');
  if (edit) {
    e.stopPropagation();
    return openSdModal(Number(edit.dataset.sdEdit));
  }
  if (e.target.closest('#sd-add-btn')) return openSdModal(-1);
  const tile = e.target.closest('[data-sd-i]');
  if (tile) {
    const sc = (state.settings.shortcuts || [])[Number(tile.dataset.sdI)];
    if (sc) send({ t: 'nav', input: sc.url, mode: 'new' });
  }
});

$('#sd-cancel')?.addEventListener('click', () => { $('#sd-modal').hidden = true; });
$('#sd-delete')?.addEventListener('click', () => {
  if (sdEditIndex < 0) return;
  const list = [...(state.settings.shortcuts || [])];
  list.splice(sdEditIndex, 1);
  state.settings.shortcuts = list;
  $('#sd-modal').hidden = true;
  renderSpeedDial();
  send({ t: 'set', key: 'shortcuts', value: list });
});

$('#sd-modal')?.addEventListener('submit', (e) => {
  e.preventDefault();
  let url = $('#sd-url').value.trim();
  if (!url) return;
  if (!/^[a-z]+:\/\//i.test(url)) url = `https://${url}`;
  let name = $('#sd-name').value.trim();
  if (!name) name = hostFromUrl(url).replace(/^www\./, '') || url;
  const list = [...(state.settings.shortcuts || [])];
  if (sdEditIndex >= 0) list[sdEditIndex] = { name, url };
  else if (list.length < 6) list.push({ name, url });
  state.settings.shortcuts = list;
  $('#sd-modal').hidden = true;
  renderSpeedDial();
  send({ t: 'set', key: 'shortcuts', value: list });
});
for (const b of $$('[data-offer]')) b.addEventListener('click', () => send({ t: 'pw', op: 'offer', act: b.dataset.offer }));
for (const b of $$('[data-perm]')) b.addEventListener('click', () => send({ t: 'perm', decision: b.dataset.perm }));

document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && overlay) { e.preventDefault(); closeOverlay(); }
});


if (host) {
  host.addEventListener('message', (e) => {
    const m = e.data;
    switch (m.t) {
      case 'state':
        state = m;
        render();
        break;
      case 'open':
        hostOpened(m.what, m.snap);
        break;
      case 'morph':
        morph(m);
        break;
      case 'thawed':
        if (!overlay) requestAnimationFrame(hideSnap);
        break;
      case 'complete':
        if (m.seq === completeSeq) {
          hist = m.items;
          if (overlay === 'cmd') updateCmd();
          if (overlay === 'history') renderHistoryPanel();
        }
        break;
      case 'recent':
        hist = m.items;
        if (overlay === 'cmd') updateCmd();
        if (overlay === 'history') renderHistoryPanel();
        break;
      case 'scroll': {
        const el = nodes.get(m.id);
        const read = el && $('.read', el);
        if (read) read.style.transform = `scaleX(${m.r})`;
        const t = state.tabs.find((t) => t.id === m.id);
        if (t) t.scroll = m.r;
        break;
      }
      case 'toast':
        toast(m.text, [], Math.max(3000, m.text.length * 45));
        break;
      case 'pw':
        onPw(m);
        break;
      case 'smoke':
        if (m.type && overlay === 'cmd') {
          $('#cmd-input').value = m.type;
          $('#cmd-input').dispatchEvent(new Event('input'));
        }
        if (m.close) closeOverlay();
        break;
    }
  });
}

addEventListener('resize', () => requestAnimationFrame(reportLayout));

applyMode();
render();

// --- Interactive Quick Notes Checklist ---
const DEFAULT_NOTES = [
  { text: 'Review UI tokens', done: true },
  { text: 'Deploy v2.4 build', done: false },
  { text: 'Update design system', done: false },
];

function getChecklist() {
  try {
    const raw = localStorage.getItem('psb_notes_list');
    return raw ? JSON.parse(raw) : DEFAULT_NOTES;
  } catch {
    return DEFAULT_NOTES;
  }
}

function renderChecklist() {
  const ul = $('#sd-checklist');
  if (!ul) return;
  const list = getChecklist();
  ul.innerHTML = list
    .map(
      (n, i) =>
        `<li class="${n.done ? 'done' : ''}" data-note-i="${i}"><span class="sd-chk">${n.done ? '✓' : ''}</span><span>${esc(n.text)}</span></li>`
    )
    .join('');
}

$('#sd-checklist')?.addEventListener('click', (e) => {
  const li = e.target.closest('[data-note-i]');
  if (!li) return;
  const list = getChecklist();
  const idx = Number(li.dataset.noteI);
  if (list[idx]) list[idx].done = !list[idx].done;
  localStorage.setItem('psb_notes_list', JSON.stringify(list));
  renderChecklist();
});

$('#sd-new-note')?.addEventListener('click', () => {
  const text = prompt('New quick note:');
  if (!text || !text.trim()) return;
  const list = getChecklist();
  list.push({ text: text.trim(), done: false });
  localStorage.setItem('psb_notes_list', JSON.stringify(list));
  renderChecklist();
});

renderChecklist();

$$('[data-sync-pref]').forEach((btn) => {
  const k = `psb_sync_${btn.dataset.syncPref}`;
  const on = localStorage.getItem(k) !== '0';
  btn.classList.toggle('on', on);
  btn.addEventListener('click', () => {
    const next = !btn.classList.contains('on');
    btn.classList.toggle('on', next);
    localStorage.setItem(k, next ? '1' : '0');
  });
});

// --- Theme Presets, Settings Search, History Manager, QR Code & Opt-in Telemetry ---
const THEME_PRESETS = {
  aurora: { bg: '#09090f', surface: '#171722', elevated: '#20202d', accent: '#f52d63', accent2: '#9556ff' },
  'aurora-dark': { bg: '#07070c', surface: '#12121b', elevated: '#1a1a27', accent: '#fa1e4e', accent2: '#8b5cf6' },
  'midnight-purple': { bg: '#0b0816', surface: '#161128', elevated: '#211a3b', accent: '#a855f7', accent2: '#6366f1' },
  'crimson-night': { bg: '#0d070a', surface: '#190f15', elevated: '#261720', accent: '#fb2457', accent2: '#e11d48' },
  obsidian: { bg: '#0c0c0e', surface: '#16161a', elevated: '#222228', accent: '#38bdf8', accent2: '#818cf8' },
  graphite: { bg: '#141519', surface: '#1e2026', elevated: '#292c34', accent: '#f43f5e', accent2: '#a78bfa' },
  'pure-black': { bg: '#000000', surface: '#0a0a0a', elevated: '#151515', accent: '#fa1e4e', accent2: '#8b5cf6' },
  'minimal-light': { bg: '#f4f2f7', surface: '#faf9fc', elevated: '#ffffff', accent: '#e11d48', accent2: '#7c3aed' },
  'pearl-light': { bg: '#f8fafc', surface: '#ffffff', elevated: '#f1f5f9', accent: '#db2777', accent2: '#7c3aed' },
};

function applyThemePreset(name) {
  const p = THEME_PRESETS[name];
  if (!p) return;
  const r = document.documentElement.style;
  r.setProperty('--bg', p.bg);
  r.setProperty('--surface', p.surface);
  r.setProperty('--elevated', p.elevated);
  r.setProperty('--accent', p.accent);
  r.setProperty('--accent2', p.accent2);
  localStorage.setItem('psb_theme_preset', name);
  if (name === 'minimal-light' || name === 'pearl-light') {
    document.documentElement.dataset.theme = 'light';
  } else {
    document.documentElement.dataset.theme = 'dark';
  }
}

const savedPreset = localStorage.getItem('psb_theme_preset');
if (savedPreset && THEME_PRESETS[savedPreset]) applyThemePreset(savedPreset);
const savedCustomAccent = localStorage.getItem('psb_custom_accent');
if (savedCustomAccent) document.documentElement.style.setProperty('--accent', savedCustomAccent);

$('#theme-preset')?.addEventListener('change', (e) => {
  applyThemePreset(e.target.value);
  toast(`Applied ${e.target.selectedOptions[0].text} theme`);
});
if ($('#theme-preset') && savedPreset) $('#theme-preset').value = savedPreset;

$('#set-accent')?.addEventListener('input', (e) => {
  document.documentElement.style.setProperty('--accent', e.target.value);
  localStorage.setItem('psb_custom_accent', e.target.value);
});
if ($('#set-accent') && savedCustomAccent) $('#set-accent').value = savedCustomAccent;

$('#set-search')?.addEventListener('input', (e) => {
  const q = e.target.value.trim().toLowerCase();
  for (const row of $$('#settings .row')) {
    const txt = row.textContent.toLowerCase();
    row.style.display = !q || txt.includes(q) ? '' : 'none';
  }
});

// History Manager
let histItems = [];
function openHistoryPanel() {
  if (overlay && overlay !== 'history') closeSections();
  overlay = 'history';
  app.classList.add('dim');
  send({ t: 'hide' });
  send({ t: 'complete', seq: ++completeSeq, q: '' });
  reveal($('#history'));
  renderHistoryPanel();
}
function renderHistoryPanel() {
  const q = ($('#hist-search')?.value || '').trim().toLowerCase();
  const list = (hist.length ? hist : histItems).filter(
    (h) => !q || (h.title || '').toLowerCase().includes(q) || (h.url || '').toLowerCase().includes(q)
  );
  $('#hist-empty').hidden = list.length > 0;
  $('#hist-list').innerHTML = list
    .slice(0, 80)
    .map(
      (h) =>
        `<li class="hist-row" data-hurl="${esc(h.url)}"><div class="bm-info"><span class="hist-ttl">${esc(h.title || h.url)}</span><span class="hist-url">${esc(h.url)}</span></div></li>`
    )
    .join('');
}
$('#hist-open-btn')?.addEventListener('click', openHistoryPanel);
$('#open-history-btn')?.addEventListener('click', openHistoryPanel);
$('#hist-search')?.addEventListener('input', renderHistoryPanel);
$('#hist-list')?.addEventListener('click', (e) => {
  const row = e.target.closest('.hist-row');
  if (!row) return;
  const u = row.dataset.hurl;
  closeOverlay();
  if (u) send({ t: 'nav', input: u, mode: 'new' });
});
$('#hist-clear-btn')?.addEventListener('click', () => {
  send({ t: 'clearHistory' });
  hist = [];
  histItems = [];
  renderHistoryPanel();
  toast('History cleared');
});
$('#history')?.addEventListener('pointerdown', (e) => { if (e.target.id === 'history') closeOverlay(); });

// Deterministic visual QR-style matrix / URL share modal
function openQrModal() {
  const t = state.tabs.find((x) => x.id === state.active);
  const url = t?.url || 'https://ps-browser-admin.pages.dev';
  if (overlay && overlay !== 'qr') closeSections();
  overlay = 'qr';
  app.classList.add('dim');
  send({ t: 'hide' });
  $('#qr-url-label').textContent = url;
  const canvas = $('#qr-canvas');
  if (canvas) {
    const ctx = canvas.getContext('2d');
    const size = 21;
    const cell = Math.floor(canvas.width / size);
    ctx.fillStyle = '#ffffff';
    ctx.fillRect(0, 0, canvas.width, canvas.height);
    ctx.fillStyle = '#09090f';
    const finder = (ox, oy) => {
      for (let y = 0; y < 7; y++) for (let x = 0; x < 7; x++) {
        if (x === 0 || x === 6 || y === 0 || y === 6 || (x >= 2 && x <= 4 && y >= 2 && y <= 4)) {
          ctx.fillRect((ox + x) * cell, (oy + y) * cell, cell, cell);
        }
      }
    };
    finder(0, 0); finder(size - 7, 0); finder(0, size - 7);
    let hash = 2166136261;
    for (let i = 0; i < url.length; i++) hash = Math.imul(hash ^ url.charCodeAt(i), 16777619);
    for (let y = 0; y < size; y++) for (let x = 0; x < size; x++) {
      const inFinder = (x < 8 && y < 8) || (x >= size - 8 && y < 8) || (x < 8 && y >= size - 8);
      if (inFinder) continue;
      hash = Math.imul(hash ^ (x * 31 + y * 17), 16777619);
      if ((hash >>> 31) === 1) ctx.fillRect(x * cell, y * cell, cell, cell);
    }
  }
  reveal($('#qr-modal'));
}
$('#qr-btn')?.addEventListener('click', openQrModal);
$('#qr-copy-btn')?.addEventListener('click', () => {
  navigator.clipboard.writeText($('#qr-url-label').textContent).then(() => toast('URL copied'));
});
$('#qr-modal')?.addEventListener('pointerdown', (e) => { if (e.target.id === 'qr-modal') closeOverlay(); });

// Opt-in Anonymous Telemetry Ping
const telBtn = $('#set-telemetry');
if (telBtn) {
  const on = localStorage.getItem('psb_telemetry') === '1';
  telBtn.classList.toggle('on', on);
  telBtn.addEventListener('click', () => {
    const next = !telBtn.classList.contains('on');
    telBtn.classList.toggle('on', next);
    localStorage.setItem('psb_telemetry', next ? '1' : '0');
    toast(next ? 'Anonymous shield telemetry enabled' : 'Telemetry disabled');
  });
}
if (localStorage.getItem('psb_telemetry') === '1') {
  let cid = localStorage.getItem('psb_client_id');
  if (!cid) { cid = crypto.randomUUID(); localStorage.setItem('psb_client_id', cid); }
  fetch('https://psb-cloud-worker.vinecity.workers.dev/api/analytics/ping', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      clientId: cid,
      platform: 'windows',
      appVersion: '0.2.0',
      trackersBlocked: Number(state?.stats?.blocked || 0),
    }),
  }).catch(() => {});
}

// --- Remote Live UI (jsDelivr CDN) & Cloudflare Edge E2EE Sync ---
const REMOTE_CDN = 'https://cdn.jsdelivr.net/gh/pahansathsara837-del/PS-Browser@main/remote';
const DEFAULT_WORKER = 'https://psb-cloud-worker.vinecity.workers.dev';
let remoteInfo = { uiVer: 'local', shieldVer: 'local' };

function openCloudDrawer() {
  if (overlay && overlay !== 'cloud') closeSections();
  overlay = 'cloud';
  app.classList.add('dim');
  send({ t: 'hide' });
  reveal($('#cloud'));
  renderCloudState();
}

$('#cloud-btn')?.addEventListener('click', openCloudDrawer);

async function fetchRemoteConfig(manual = false) {
  try {
    const bust = `?t=${Math.floor(Date.now() / 60000)}`;
    const [uiRes, annRes, shieldRes] = await Promise.all([
      fetch(`${REMOTE_CDN}/ui-config.json${bust}`),
      fetch(`${REMOTE_CDN}/announcements.json${bust}`),
      fetch(`${REMOTE_CDN}/shield-rules.json${bust}`),
    ]);
    if (uiRes.ok) {
      const ui = await uiRes.json();
      remoteInfo.uiVer = ui.version || '1.0.0';
      if (ui.theme) {
        if (ui.theme.accent) document.documentElement.style.setProperty('--accent', ui.theme.accent);
        if (ui.theme.accent2) document.documentElement.style.setProperty('--accent2', ui.theme.accent2);
        if (ui.theme.bg) document.documentElement.style.setProperty('--bg', ui.theme.bg);
      }
      if (ui.startPage?.searchPlaceholder && $('#sd-input')) {
        $('#sd-input').placeholder = ui.startPage.searchPlaceholder;
      }
    }
    if (shieldRes.ok) {
      const sh = await shieldRes.json();
      remoteInfo.shieldVer = sh.version || '2.4.18';
    }
    if (annRes.ok) {
      const annData = await annRes.json();
      const active = (annData.announcements || []).find(
        (a) => a.active && localStorage.getItem(`psb_ann_dim_${a.id}`) !== '1'
      );
      const bar = $('#remote-ann');
      if (active && bar) {
        $('#ann-badge').textContent = active.badge || 'LIVE';
        $('#ann-text').textContent = `${active.title} — ${active.message}`;
        const actBtn = $('#ann-act');
        actBtn.textContent = active.actionLabel || 'Open';
        actBtn.hidden = active.action === 'dismiss';
        actBtn.onclick = () => {
          if (active.action === 'open-cloud-drawer') openCloudDrawer();
          else if (active.action === 'open-settings') send({ t: 'open', what: 'settings' });
        };
        $('#ann-close').onclick = () => {
          localStorage.setItem(`psb_ann_dim_${active.id}`, '1');
          bar.hidden = true;
        };
        bar.hidden = false;
      }
    }
    renderCloudState();
    if (manual) toast(`Live UI v${remoteInfo.uiVer} & Shield v${remoteInfo.shieldVer} synced`);
  } catch {
    if (manual) toast('Could not reach jsDelivr CDN (offline)');
  }
}

function renderCloudState() {
  const meta = $('#remote-meta');
  if (meta) meta.textContent = `UI Config: v${remoteInfo.uiVer} • Shield Rules: v${remoteInfo.shieldVer}`;
  const token = localStorage.getItem('psb_cloud_token');
  const email = localStorage.getItem('psb_cloud_email');
  const worker = localStorage.getItem('psb_cloud_worker') || DEFAULT_WORKER;
  if ($('#cloud-worker') && !$('#cloud-worker').value) $('#cloud-worker').value = worker;
  if ($('#cloud-auth-box')) $('#cloud-auth-box').hidden = Boolean(token);
  if ($('#cloud-sync-box')) $('#cloud-sync-box').hidden = !token;
  if (token && $('#cloud-user-meta')) {
    const last = localStorage.getItem('psb_cloud_last') || 'never';
    $('#cloud-user-meta').textContent = `${email || 'Signed in'} • Last sync: ${last}`;
  }
}

async function deriveSyncKey(pass, email) {
  const enc = new TextEncoder();
  const base = await crypto.subtle.importKey('raw', enc.encode(pass), 'PBKDF2', false, ['deriveKey']);
  return crypto.subtle.deriveKey(
    { name: 'PBKDF2', salt: enc.encode(`psb-e2ee:${email}`), iterations: 100000, hash: 'SHA-256' },
    base,
    { name: 'AES-GCM', length: 256 },
    false,
    ['encrypt', 'decrypt']
  );
}

async function encryptVault(obj, pass, email) {
  const key = await deriveSyncKey(pass, email);
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const data = new TextEncoder().encode(JSON.stringify(obj));
  const ct = await crypto.subtle.encrypt({ name: 'AES-GCM', iv }, key, data);
  return {
    iv: btoa(String.fromCharCode(...iv)),
    ciphertext: btoa(String.fromCharCode(...new Uint8Array(ct))),
  };
}

async function decryptVault(ciphertextB64, ivB64, pass, email) {
  const key = await deriveSyncKey(pass, email);
  const iv = Uint8Array.from(atob(ivB64), (c) => c.charCodeAt(0));
  const ct = Uint8Array.from(atob(ciphertextB64), (c) => c.charCodeAt(0));
  const pt = await crypto.subtle.decrypt({ name: 'AES-GCM', iv }, key, ct);
  return JSON.parse(new TextDecoder().decode(pt));
}

async function cloudAuth(endpoint) {
  const worker = ($('#cloud-worker').value || DEFAULT_WORKER).trim().replace(/\/$/, '');
  const email = ($('#cloud-email').value || '').trim();
  const password = $('#cloud-pass').value || '';
  if (!worker || !email || password.length < 8) {
    $('#cloud-status').textContent = 'Enter Worker URL, email, and 8+ char password';
    return;
  }
  localStorage.setItem('psb_cloud_worker', worker);
  $('#cloud-status').textContent = 'Connecting to Cloudflare Edge...';
  try {
    const res = await fetch(`${worker}${endpoint}`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ email, password }),
    });
    const data = await res.json();
    if (!res.ok) {
      $('#cloud-status').textContent = data.error || 'Auth failed';
      return;
    }
    localStorage.setItem('psb_cloud_token', data.token);
    localStorage.setItem('psb_cloud_email', email);
    sessionStorage.setItem('psb_cloud_pass', password);
    renderCloudState();
    toast('Signed in to PS Cloud');
  } catch (e) {
    $('#cloud-status').textContent = 'Network error: ' + e.message;
  }
}

$('#check-remote-btn')?.addEventListener('click', () => fetchRemoteConfig(true));
$('#cloud-login')?.addEventListener('click', () => cloudAuth('/api/auth/login'));
$('#cloud-register')?.addEventListener('click', () => cloudAuth('/api/auth/register'));
$('#cloud-logout')?.addEventListener('click', () => {
  localStorage.removeItem('psb_cloud_token');
  sessionStorage.removeItem('psb_cloud_pass');
  renderCloudState();
});

$('#cloud-push')?.addEventListener('click', async () => {
  const worker = localStorage.getItem('psb_cloud_worker') || DEFAULT_WORKER;
  const token = localStorage.getItem('psb_cloud_token');
  const email = localStorage.getItem('psb_cloud_email');
  const pass = sessionStorage.getItem('psb_cloud_pass');
  if (!worker || !token || !pass) return toast('Re-enter password to encrypt vault');
  const payload = {
    notes: localStorage.getItem('psb_notes') || '',
    shortcuts: state.settings.shortcuts || [],
    bookmarks: state.bookmarks || [],
    workspaces: state.workspaces || [],
  };
  const enc = await encryptVault(payload, pass, email);
  const res = await fetch(`${worker}/api/sync/vault`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${token}` },
    body: JSON.stringify(enc),
  });
  if (res.ok) {
    localStorage.setItem('psb_cloud_last', new Date().toLocaleTimeString());
    renderCloudState();
    toast('Encrypted vault uploaded to Cloudflare D1');
  } else toast('Upload failed');
});

$('#cloud-pull')?.addEventListener('click', async () => {
  const worker = localStorage.getItem('psb_cloud_worker') || DEFAULT_WORKER;
  const token = localStorage.getItem('psb_cloud_token');
  const email = localStorage.getItem('psb_cloud_email');
  const pass = sessionStorage.getItem('psb_cloud_pass');
  if (!worker || !token || !pass) return toast('Re-enter password to decrypt vault');
  try {
    const res = await fetch(`${worker}/api/sync/vault`, {
      headers: { Authorization: `Bearer ${token}` },
    });
    const data = await res.json();
    if (!data.vault) return toast('No cloud backup found yet');
    const dec = await decryptVault(data.vault.ciphertext, data.vault.iv, pass, email);
    if (typeof dec.notes === 'string') {
      localStorage.setItem('psb_notes', dec.notes);
      if ($('#sd-notes')) $('#sd-notes').value = dec.notes;
    }
    if (Array.isArray(dec.shortcuts)) {
      state.settings.shortcuts = dec.shortcuts;
      renderSpeedDial();
      send({ t: 'set', key: 'shortcuts', value: dec.shortcuts });
    }
    localStorage.setItem('psb_cloud_last', new Date().toLocaleTimeString());
    renderCloudState();
    toast('Vault restored from Cloudflare D1');
  } catch {
    toast('Decryption failed (wrong password?)');
  }
});

requestAnimationFrame(() => {
  app.classList.remove('booting');
  send({ t: 'ready' });
  reportLayout();
  fetchRemoteConfig(false);
});
