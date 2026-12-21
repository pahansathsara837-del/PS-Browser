const $ = (id) => document.getElementById(id);
const esc = (v) => String(v ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
const store = {
  get: (k) => { try { return localStorage.getItem(k) || ""; } catch { return ""; } },
  set: (k, v) => { try { localStorage.setItem(k, v); } catch { /* private mode */ } },
};

const PRESETS = [
  { name: "Crimson-Violet Aurora", accent: "#ff2d5f", accent2: "#8b5cf6" },
  { name: "Ocean Neon", accent: "#22d3ee", accent2: "#6366f1" },
  { name: "Sunset Ember", accent: "#fb923c", accent2: "#ec4899" },
  { name: "Forest Glow", accent: "#34d399", accent2: "#06b6d4" },
];

const state = {
  cfg: {
    repo: store.get("psb_repo") || "pahansathsara837-del/PS-Browser",
    pat: store.get("psb_gh_pat"),
    workerUrl: store.get("psb_worker_url") || "https://psb-cloud-worker.vinecity.workers.dev",
    adminSecret: store.get("psb_admin_secret"),
  },
  ui: null,
  announcements: { announcements: [] },
  shield: { trackerDomains: [] },
  shortcuts: { shortcuts: [] },
  saved: {}, // JSON snapshots of what is live on the CDN, to flag unpublished changes
  loaded: false,
};

let toastTimer = 0;
function toast(msg) {
  const el = $("toast");
  el.textContent = msg;
  el.hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => { el.hidden = true; }, 3800);
}

/* ───────── navigation ───────── */
const TITLES = {
  overview: "PS Browser Cloud Control Panel",
  ui: "Remote UI & Themes",
  announcements: "Announcements",
  shield: "Ad-Block Rules",
  shortcuts: "Speed Dial Defaults",
  cloud: "Cloud Sync & Users",
  releases: "Releases",
};

function showTab(name) {
  document.querySelectorAll(".nav-btn").forEach((b) => b.classList.toggle("active", b.dataset.tab === name));
  document.querySelectorAll(".tab-panel").forEach((p) => p.classList.toggle("active", p.id === `tab-${name}`));
  $("page-title").textContent = TITLES[name] || name;
  if (name === "releases") loadReleases();
}
document.querySelectorAll(".nav-btn").forEach((b) => b.addEventListener("click", () => showTab(b.dataset.tab)));

const SEARCH_KEYS = {
  overview: "overview install stats push publish preview rollout",
  ui: "theme ui color accent greeting placeholder flags",
  announcements: "announcement banner message news",
  shield: "ad block tracker shield rules domain",
  shortcuts: "speed dial shortcut tiles",
  cloud: "cloud sync users worker vault secret token connection",
  releases: "release version download",
};
$("top-search").addEventListener("keydown", (e) => {
  if (e.key !== "Enter") return;
  const q = e.target.value.trim().toLowerCase();
  if (!q) return;
  const hit = Object.entries(SEARCH_KEYS).find(([, words]) => words.split(" ").some((w) => w.startsWith(q) || q.startsWith(w)));
  if (hit) showTab(hit[0]);
  else toast(`No setting matches "${e.target.value.trim()}"`);
});

/* ───────── data loading ───────── */
const rawUrl = (path) => `https://raw.githubusercontent.com/${state.cfg.repo}/main/remote/${path}?t=${Date.now()}`;

function defaultUi() {
  return {
    version: "1.0.0",
    updatedAt: new Date().toISOString(),
    channel: "stable",
    forceTheme: false,
    theme: { name: PRESETS[0].name, accent: PRESETS[0].accent, accent2: PRESETS[0].accent2, aurora: PRESETS[0].accent2, bg: "#09080e" },
    banner: { enabled: false, text: "" },
    startPage: { greetingSuffix: "PS Browser", searchPlaceholder: "Ask anything or search the web..." },
    features: { cloudSync: true, remoteAnnouncements: true, cosmeticShield: true, pqcTransport: true },
  };
}

async function getJson(path) {
  const r = await fetch(rawUrl(path));
  if (!r.ok) throw new Error(`${path}: ${r.status}`);
  return r.json();
}

function setCdn(ok, text) {
  const p = $("cdn-status");
  p.classList.toggle("ok", ok);
  p.classList.toggle("bad", !ok);
  p.lastElementChild.textContent = text;
}

async function loadAllRemote(quiet) {
  try {
    const [ui, ann, sd, shield] = await Promise.all([
      getJson("ui-config.json"), getJson("announcements.json"), getJson("shortcuts.json"), getJson("shield-rules.json"),
    ]);
    const base = defaultUi();
    state.ui = { ...base, ...ui, theme: { ...base.theme, ...ui.theme }, banner: { ...base.banner, ...ui.banner }, startPage: { ...base.startPage, ...ui.startPage }, features: { ...base.features, ...ui.features } };
    state.ui.theme.aurora = state.ui.theme.aurora || state.ui.theme.accent2;
    state.announcements = { ...ann, announcements: ann.announcements || [] };
    state.shortcuts = { ...sd, shortcuts: sd.shortcuts || [] };
    state.shield = { ...shield, trackerDomains: shield.trackerDomains || [] };
    state.loaded = true;
    snapshotSaved();
    setCdn(true, "jsDelivr CDN: Online");
    renderAll();
    await loadWorkerStats();
    if (!quiet) toast("Live manifests loaded");
  } catch (err) {
    if (!state.ui) state.ui = defaultUi();
    setCdn(false, "jsDelivr CDN: Offline");
    renderAll();
    toast(`Could not load manifests. ${err.message}`);
  }
}

function snapshotSaved() {
  state.saved = {
    ui: JSON.stringify(buildUi(true)),
    ann: JSON.stringify(state.announcements.announcements),
    shield: JSON.stringify([state.shield.version, state.shield.trackerDomains]),
    sd: JSON.stringify(state.shortcuts.shortcuts),
  };
}

/* ───────── worker stats ───────── */
const fmt = (n) => Number(n).toLocaleString();

async function loadWorkerStats() {
  const { workerUrl, adminSecret } = state.cfg;
  if (!/^https:\/\//i.test(workerUrl) || !adminSecret) return;
  try {
    const res = await fetch(`${workerUrl.replace(/\/$/, "")}/api/admin/stats`, { headers: { "X-Admin-Secret": adminSecret } });
    if (!res.ok) { $("kpi-installs-badge").textContent = res.status === 403 ? "Wrong secret" : "Offline"; return; }
    const d = await res.json();
    const installs = (d.installs || []).reduce((a, b) => a + b.count, 0);
    $("kpi-installs").textContent = fmt(installs);
    $("kpi-installs-badge").textContent = "Live";
    $("kpi-platforms").textContent = (d.installs || []).map((i) => `${i.platform}: ${fmt(i.count)}`).join(" · ") || "No installs yet";
    $("kpi-vaults").textContent = fmt(d.vaultCount ?? 0);
    $("kpi-vaults-badge").textContent = "Live";
    $("kpi-users").textContent = `${fmt(d.userCount ?? 0)} accounts`;
    $("cloud-users").textContent = fmt(d.userCount ?? 0);
    $("cloud-vaults").textContent = fmt(d.vaultCount ?? 0);
    $("cloud-platforms").textContent = String((d.installs || []).length);
    const days = (d.daily || []).slice().reverse();
    const series = days.map((x) => x.trackers_blocked || 0);
    $("kpi-blocked").textContent = fmt(series.length ? series[series.length - 1] : 0);
    $("kpi-blocked-sub").textContent = `Last ${series.length} days`;
    drawBars(series);
    drawSpark(days.map((x) => x.installs || x.trackers_blocked || 0));
  } catch {
    $("kpi-installs-badge").textContent = "Offline";
  }
}

function drawSpark(series) {
  const s = $("spark-installs");
  if (series.length < 2) { s.innerHTML = ""; return; }
  const max = Math.max(...series, 1), min = Math.min(...series);
  const pts = series.map((v, i) => `${(i / (series.length - 1)) * 76 + 2},${26 - ((v - min) / (max - min || 1)) * 22}`).join(" ");
  s.innerHTML = `<polyline fill="none" stroke="url(#psg)" stroke-width="2" points="${pts}"/>`;
}
function drawBars(series) {
  const s = $("bars-blocked");
  const last = series.slice(-10);
  if (!last.length) { s.innerHTML = ""; return; }
  const max = Math.max(...last, 1);
  s.innerHTML = last.map((v, i) => { const h = Math.max(3, (v / max) * 26); return `<rect x="${i * 6}" y="${28 - h}" width="4" height="${h}" rx="1.5"/>`; }).join("");
}

/* ───────── UI config draft ───────── */
function buildUi(forCompare) {
  const u = state.ui;
  return {
    version: u.version,
    ...(forCompare ? {} : { updatedAt: new Date().toISOString() }),
    channel: u.channel || "stable",
    forceTheme: !!u.forceTheme,
    theme: { name: u.theme.name, accent: u.theme.accent, accent2: u.theme.accent2, aurora: u.theme.accent2, bg: u.theme.bg },
    banner: { enabled: !!u.banner.enabled, text: u.banner.text || "" },
    startPage: { greetingSuffix: u.startPage.greetingSuffix, searchPlaceholder: u.startPage.searchPlaceholder },
    features: { ...u.features },
  };
}

function renderUi(except) {
  const u = state.ui;
  if (!u) return;
  const set = (id, v) => { const el = $(id); if (el && el !== except && el.value !== v) el.value = v; };
  const chk = (id, v) => { const el = $(id); if (el) el.checked = !!v; };
  set("ui-version", u.version);
  set("ui-theme-name", u.theme.name);
  set("ui-accent", u.theme.accent);
  set("ui-accent2", u.theme.accent2);
  set("ui-bg", u.theme.bg);
  set("ui-greeting", u.startPage.greetingSuffix || "");
  set("ui-placeholder", u.startPage.searchPlaceholder || "");
  set("banner-text", u.banner.text || "");
  set("banner-text2", u.banner.text || "");
  chk("flag-force", u.forceTheme);
  chk("flag-banner", u.banner.enabled);
  chk("flag-cloud", u.features.cloudSync);
  chk("flag-ann", u.features.remoteAnnouncements);
  chk("flag-cosmetic", u.features.cosmeticShield);
  chk("flag-pqc", u.features.pqcTransport);

  const sel = $("preset");
  if (!sel.options.length) sel.innerHTML = PRESETS.map((p, i) => `<option value="${i}">${esc(p.name)}</option>`).join("") + `<option value="custom">Custom</option>`;
  const idx = PRESETS.findIndex((p) => p.accent.toLowerCase() === u.theme.accent.toLowerCase() && p.accent2.toLowerCase() === u.theme.accent2.toLowerCase());
  sel.value = idx >= 0 ? String(idx) : "custom";
  $("sw-a").style.background = u.theme.accent;
  $("sw-b").style.background = u.theme.accent2;

  if (except !== $("json-view")) $("json-view").value = JSON.stringify(buildUi(false), null, 2);
  $("live-tag").textContent = `v${u.version} Live`;

  const mock = $("mock");
  mock.style.setProperty("--a", u.theme.accent);
  mock.style.setProperty("--b", u.theme.accent2);
  mock.style.setProperty("--bg", u.theme.bg);
  const banner = $("mock-banner");
  banner.hidden = !u.banner.enabled;
  banner.textContent = u.banner.text || "Banner message";
  $("mock-search").style.borderColor = u.theme.accent2;
  updateDraftState();
}

function updateDraftState() {
  const dirty = state.loaded && JSON.stringify(buildUi(true)) !== state.saved.ui;
  $("draft-state").textContent = dirty ? "Unpublished changes" : "No unpublished changes";
  $("draft-state").style.color = dirty ? "var(--warn)" : "";
}

function bindUi() {
  const text = (id, apply) => $(id).addEventListener("input", (e) => { apply(e.target.value); renderUi(e.target); renderRollouts(); });
  const check = (id, apply) => $(id).addEventListener("change", (e) => { apply(e.target.checked); renderUi(); renderRollouts(); });
  text("ui-version", (v) => { state.ui.version = v.trim() || "1.0.0"; });
  text("ui-theme-name", (v) => { state.ui.theme.name = v; });
  text("ui-accent", (v) => { state.ui.theme.accent = v; });
  text("ui-accent2", (v) => { state.ui.theme.accent2 = v; });
  text("ui-bg", (v) => { state.ui.theme.bg = v; });
  text("ui-greeting", (v) => { state.ui.startPage.greetingSuffix = v; });
  text("ui-placeholder", (v) => { state.ui.startPage.searchPlaceholder = v; });
  text("banner-text", (v) => { state.ui.banner.text = v; });
  text("banner-text2", (v) => { state.ui.banner.text = v; });
  check("flag-force", (v) => { state.ui.forceTheme = v; });
  check("flag-banner", (v) => { state.ui.banner.enabled = v; });
  check("flag-cloud", (v) => { state.ui.features.cloudSync = v; });
  check("flag-ann", (v) => { state.ui.features.remoteAnnouncements = v; });
  check("flag-cosmetic", (v) => { state.ui.features.cosmeticShield = v; });
  check("flag-pqc", (v) => { state.ui.features.pqcTransport = v; });

  $("preset").addEventListener("change", (e) => {
    const p = PRESETS[Number(e.target.value)];
    if (!p) return;
    Object.assign(state.ui.theme, { name: p.name, accent: p.accent, accent2: p.accent2, aurora: p.accent2 });
    renderUi();
    renderRollouts();
  });

  $("json-view").addEventListener("input", (e) => {
    const err = $("json-error");
    try {
      const j = JSON.parse(e.target.value);
      if (typeof j !== "object" || !j || !j.theme) throw new Error('Config needs a "theme" object');
      const base = defaultUi();
      state.ui = { ...base, ...j, theme: { ...base.theme, ...j.theme }, banner: { ...base.banner, ...j.banner }, startPage: { ...base.startPage, ...j.startPage }, features: { ...base.features, ...j.features } };
      state.ui.theme.aurora = state.ui.theme.aurora || state.ui.theme.accent2;
      err.hidden = true;
      renderUi(e.target);
      renderRollouts();
    } catch (ex) {
      err.textContent = `Invalid JSON: ${ex.message}`;
      err.hidden = false;
    }
  });

  $("push-tabs").addEventListener("click", (e) => {
    const b = e.target.closest("[data-push]");
    if (!b) return;
    document.querySelectorAll("#push-tabs button").forEach((x) => x.classList.toggle("on", x === b));
    document.querySelectorAll(".push-pane").forEach((p) => { p.hidden = p.dataset.pane !== b.dataset.push; });
  });
}

const COLOR = /^#[0-9a-f]{6}$/i;
$("btn-publish-ui").addEventListener("click", async (e) => {
  const u = state.ui;
  if (![u.theme.accent, u.theme.accent2, u.theme.bg].every((c) => COLOR.test(c))) return toast("Colors must be 6-digit hex values");
  if (u.banner.enabled && !u.banner.text.trim()) return toast("Add a banner message or turn the banner off");
  if (!$("json-error").hidden) return toast("Fix the JSON before publishing");
  e.currentTarget.disabled = true;
  const ok = await publishToGitHub("ui-config.json", buildUi(false));
  e.currentTarget.disabled = false;
  if (ok) { state.saved.ui = JSON.stringify(buildUi(true)); updateDraftState(); renderRollouts(true); }
});

/* ───────── rollouts table ───────── */
function ago(iso) {
  const t = Date.parse(iso || "");
  if (!t) return "Not pushed";
  const m = Math.max(0, Math.round((Date.now() - t) / 60000));
  if (m < 1) return "just now";
  if (m < 60) return `${m}m ago`;
  if (m < 1440) return `${Math.round(m / 60)}h ago`;
  return `${Math.round(m / 1440)}d ago`;
}

function renderRollouts(justPushed) {
  const now = new Date().toISOString();
  const rows = [
    { name: "ui-config.json", channel: state.ui?.channel === "stable" ? "Stable" : state.ui?.channel || "Stable", ver: `v${state.ui?.version || "-"}`, dirty: state.loaded && JSON.stringify(buildUi(true)) !== state.saved.ui, at: justPushed ? now : state.ui?.updatedAt },
    { name: "shield-rules.json", channel: "All Users", ver: `v${state.shield.version || "-"}`, dirty: state.loaded && JSON.stringify([state.shield.version, state.shield.trackerDomains]) !== state.saved.shield, at: state.shield.updatedAt },
    { name: "announcements.json", channel: "All Users", ver: `${state.announcements.announcements.filter((a) => a.active).length} active`, dirty: state.loaded && JSON.stringify(state.announcements.announcements) !== state.saved.ann, at: state.announcements.updatedAt },
    { name: "shortcuts.json", channel: "Default", ver: `${state.shortcuts.shortcuts.length} shortcuts`, dirty: state.loaded && JSON.stringify(state.shortcuts.shortcuts) !== state.saved.sd, at: state.shortcuts.updatedAt },
  ];
  $("rollouts").innerHTML = rows.map((r) => `<tr><td><code>remote/${esc(r.name)}</code></td><td>${esc(r.channel)}</td><td>${esc(r.ver)}</td><td><span class="status ${r.dirty ? "warn" : "ok"}">${r.dirty ? "Unpublished" : "Published"}</span></td><td class="r">${esc(ago(r.at))}</td></tr>`).join("");
  $("kpi-rules-ver").textContent = state.shield.version ? `v${state.shield.version}` : "—";
  $("kpi-rules-sub").textContent = `${state.shield.trackerDomains.length} tracker domains`;
}

/* ───────── announcements, shield, shortcuts ───────── */
function renderAnnouncements() {
  const list = state.announcements.announcements;
  $("ann-list").innerHTML = list.length
    ? list.map((a, i) => `<div class="list-item"><div><strong>${esc(a.badge)} · ${esc(a.title)}</strong><div class="sub">${esc(a.message)}</div></div><div class="acts"><button class="btn-ghost sm" data-ann-toggle="${i}">${a.active ? "Turn off" : "Turn on"}</button><button class="btn-ghost sm" data-ann-del="${i}">Delete</button></div></div>`).join("")
    : `<div class="empty">No announcements yet. Add one above.</div>`;
}
$("ann-list").addEventListener("click", (e) => {
  const t = e.target.closest("[data-ann-toggle]"), d = e.target.closest("[data-ann-del]");
  if (t) state.announcements.announcements[Number(t.dataset.annToggle)].active ^= true;
  else if (d) state.announcements.announcements.splice(Number(d.dataset.annDel), 1);
  else return;
  renderAnnouncements(); renderRollouts();
});

function renderShield() {
  $("shield-version").value = state.shield.version || "";
  $("shield-domains").innerHTML = state.shield.trackerDomains.map((d, i) => `<span class="chip">${esc(d)}<button data-dom-del="${i}" aria-label="Remove ${esc(d)}"><svg style="width:11px;height:11px"><use href="#i-trash"/></svg></button></span>`).join("") || `<div class="empty">No domains.</div>`;
}
$("shield-domains").addEventListener("click", (e) => {
  const d = e.target.closest("[data-dom-del]");
  if (!d) return;
  state.shield.trackerDomains.splice(Number(d.dataset.domDel), 1);
  renderShield(); renderRollouts();
});
$("shield-version").addEventListener("input", (e) => { state.shield.version = e.target.value.trim(); renderRollouts(); });

function renderShortcuts() {
  const list = state.shortcuts.shortcuts;
  $("sd-list").innerHTML = list.length
    ? list.map((s, i) => `<div class="list-item"><div><strong>${esc(s.title)}</strong><div class="sub">${esc(s.url)}</div></div><button class="btn-ghost sm" data-sd-del="${i}">Remove</button></div>`).join("")
    : `<div class="empty">No shortcuts yet.</div>`;
}
$("sd-list").addEventListener("click", (e) => {
  const d = e.target.closest("[data-sd-del]");
  if (!d) return;
  state.shortcuts.shortcuts.splice(Number(d.dataset.sdDel), 1);
  renderShortcuts(); renderRollouts();
});

$("btn-add-ann").addEventListener("click", () => {
  const title = $("ann-title").value.trim(), message = $("ann-msg").value.trim();
  if (!title || !message) return toast("Add a title and a message");
  state.announcements.announcements.unshift({
    id: `ann-${Date.now()}`, active: true, badge: $("ann-badge").value.trim() || "NEW", title, message,
    actionLabel: $("ann-action-label").value.trim() || "OK", action: $("ann-action").value, dismissible: true,
  });
  $("ann-title").value = ""; $("ann-msg").value = "";
  renderAnnouncements(); renderRollouts();
});
$("btn-add-domain").addEventListener("click", () => {
  const dom = $("shield-new-domain").value.trim().toLowerCase();
  if (!/^([a-z0-9-]+\.)+[a-z]{2,}$/.test(dom)) return toast("Enter a valid domain such as tracker.example.com");
  if (!state.shield.trackerDomains.includes(dom)) state.shield.trackerDomains.push(dom);
  $("shield-new-domain").value = "";
  renderShield(); renderRollouts();
});
$("btn-add-sd").addEventListener("click", () => {
  const title = $("sd-title").value.trim(), url = $("sd-url").value.trim();
  if (!title || !/^https:\/\//i.test(url)) return toast("Add a title and an https:// URL");
  if (state.shortcuts.shortcuts.length >= 6) return toast("The start page shows 6 shortcuts at most");
  state.shortcuts.shortcuts.push({ title, url });
  $("sd-title").value = ""; $("sd-url").value = "";
  renderShortcuts(); renderRollouts();
});

const afterPublish = (key, snap) => { state.saved[key] = snap; renderRollouts(true); };
$("btn-publish-ann").addEventListener("click", async () => {
  state.announcements.updatedAt = new Date().toISOString();
  if (await publishToGitHub("announcements.json", state.announcements)) afterPublish("ann", JSON.stringify(state.announcements.announcements));
});
$("btn-publish-shield").addEventListener("click", async () => {
  state.shield.updatedAt = new Date().toISOString();
  if (await publishToGitHub("shield-rules.json", state.shield)) afterPublish("shield", JSON.stringify([state.shield.version, state.shield.trackerDomains]));
});
$("btn-publish-sd").addEventListener("click", async () => {
  state.shortcuts.updatedAt = new Date().toISOString();
  if (await publishToGitHub("shortcuts.json", state.shortcuts)) afterPublish("sd", JSON.stringify(state.shortcuts.shortcuts));
});

/* ───────── publishing ───────── */
async function publishToGitHub(filePath, obj) {
  if (!state.cfg.pat) { toast("Add your GitHub token on Cloud Sync & Users first"); showTab("cloud"); return false; }
  const api = `https://api.github.com/repos/${state.cfg.repo}/contents/remote/${filePath}`;
  const headers = { Authorization: `Bearer ${state.cfg.pat}`, Accept: "application/vnd.github+json", "Content-Type": "application/json" };
  try {
    let sha;
    const cur = await fetch(api, { headers });
    if (cur.ok) sha = (await cur.json()).sha;
    const text = `${JSON.stringify(obj, null, 2)}\n`;
    const bytes = new TextEncoder().encode(text);
    let bin = "";
    bytes.forEach((b) => { bin += String.fromCharCode(b); });
    const put = await fetch(api, { method: "PUT", headers, body: JSON.stringify({ message: `remote: update ${filePath} from the control panel`, content: btoa(bin), sha }) });
    if (!put.ok) {
      const msg = put.status === 401 || put.status === 403 ? "GitHub refused the token. Check its Contents permission." : `GitHub returned ${put.status}`;
      toast(`Publish failed. ${msg}`);
      return false;
    }
    fetch(`https://purge.jsdelivr.net/gh/${state.cfg.repo}@main/remote/${filePath}`, { mode: "no-cors" }).catch(() => {});
    toast(`Published ${filePath}`);
    return true;
  } catch (err) {
    toast(`Publish failed. ${err.message}`);
    return false;
  }
}

/* ───────── connection + releases ───────── */
$("btn-save-cfg").addEventListener("click", () => {
  state.cfg = { repo: $("cfg-repo").value.trim(), pat: $("cfg-gh-pat").value.trim(), workerUrl: $("cfg-worker-url").value.trim(), adminSecret: $("cfg-admin-secret").value.trim() };
  store.set("psb_repo", state.cfg.repo); store.set("psb_gh_pat", state.cfg.pat);
  store.set("psb_worker_url", state.cfg.workerUrl); store.set("psb_admin_secret", state.cfg.adminSecret);
  toast("Connection settings saved");
  loadAllRemote(true);
});
$("btn-refresh").addEventListener("click", () => loadAllRemote(false));

async function loadReleases() {
  const box = $("rel-list");
  $("rel-link").href = `https://github.com/${state.cfg.repo}/releases`;
  try {
    const r = await fetch(`https://api.github.com/repos/${state.cfg.repo}/releases?per_page=8`);
    if (!r.ok) throw new Error(String(r.status));
    const list = await r.json();
    box.innerHTML = list.length
      ? list.map((x) => `<div class="list-item"><div><strong>${esc(x.name || x.tag_name)}</strong> ${x.prerelease ? '<span class="status staged">Pre-release</span>' : ""}<div class="sub">${esc(x.tag_name)} · ${esc(ago(x.published_at))} · ${fmt((x.assets || []).reduce((a, b) => a + b.download_count, 0))} downloads</div></div><a class="btn-ghost sm" href="${esc(x.html_url)}" target="_blank" rel="noopener">View</a></div>`).join("")
      : `<div class="empty">No releases published yet.</div>`;
  } catch {
    box.innerHTML = `<div class="empty">Could not load releases from GitHub.</div>`;
  }
}

function renderAll() {
  renderUi();
  renderAnnouncements();
  renderShield();
  renderShortcuts();
  renderRollouts();
}

$("cfg-repo").value = state.cfg.repo;
$("cfg-gh-pat").value = state.cfg.pat;
$("cfg-worker-url").value = state.cfg.workerUrl;
$("cfg-admin-secret").value = state.cfg.adminSecret;
state.ui = defaultUi();
bindUi();
renderAll();
loadAllRemote(true);
