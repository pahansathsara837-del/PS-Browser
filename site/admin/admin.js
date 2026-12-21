const $ = (id) => document.getElementById(id);

const state = {
  cfg: {
    repo: localStorage.getItem("psb_repo") || "pahansathsara837-del/PS-Browser",
    pat: localStorage.getItem("psb_gh_pat") || "",
    workerUrl: localStorage.getItem("psb_worker_url") || "https://psb-cloud-worker.vinecity.workers.dev",
    adminSecret: localStorage.getItem("psb_admin_secret") || "",
  },
  uiConfig: null,
  announcements: null,
  shieldRules: null,
  shortcuts: null,
};

function showToast(msg) {
  const el = $("toast");
  el.textContent = msg;
  el.classList.remove("hidden");
  setTimeout(() => el.classList.add("hidden"), 3500);
}

// Tab switching
document.querySelectorAll(".nav-btn").forEach((btn) => {
  btn.addEventListener("click", () => {
    document.querySelectorAll(".nav-btn").forEach((b) => b.classList.remove("active"));
    document.querySelectorAll(".tab-panel").forEach((p) => p.classList.remove("active"));
    btn.classList.add("active");
    $(`tab-${btn.dataset.tab}`).classList.add("active");
    $("page-title").textContent = btn.textContent;
  });
});

async function fetchManifest(path) {
  if (state.cfg.pat) {
    const res = await fetch(`https://api.github.com/repos/${state.cfg.repo}/contents/remote/${path}?t=${Date.now()}`, {
      headers: {
        Authorization: `Bearer ${state.cfg.pat}`,
        Accept: "application/vnd.github.raw+json",
      },
    });
    if (res.ok) return res.json();
  }
  const raw = await fetch(`https://raw.githubusercontent.com/${state.cfg.repo}/main/remote/${path}?t=${Date.now()}`);
  if (!raw.ok) throw new Error(`HTTP ${raw.status} (Repo private? Make public for jsDelivr or save PAT in Setup)`);
  return raw.json();
}

async function loadAllRemote() {
  try {
    const [ui, ann, sd, shield] = await Promise.all([
      fetchManifest("ui-config.json"),
      fetchManifest("announcements.json"),
      fetchManifest("shortcuts.json"),
      fetchManifest("shield-rules.json"),
    ]);

    state.uiConfig = ui;
    state.announcements = ann;
    state.shortcuts = sd;
    state.shieldRules = shield;

    populateUI();
    renderAnnouncements();
    renderShield();
    renderShortcuts();
    await loadWorkerStats();
    showToast("Live manifests loaded");
  } catch (err) {
    showToast("Failed to load manifests: " + err.message);
  }
}

async function loadWorkerStats() {
  if (!state.cfg.workerUrl || !state.cfg.adminSecret) return;
  try {
    const res = await fetch(`${state.cfg.workerUrl.replace(/\/$/, "")}/api/admin/stats`, {
      headers: { "X-Admin-Secret": state.cfg.adminSecret },
    });
    if (!res.ok) return;
    const data = await res.json();
    const totalInstalls = (data.installs || []).reduce((a, b) => a + b.count, 0);
    $("kpi-installs").textContent = totalInstalls;
    $("kpi-platforms").textContent = (data.installs || []).map((i) => `${i.platform}: ${i.count}`).join(" • ") || "0 installs";
    $("kpi-vaults").textContent = data.vaultCount ?? 0;
    $("kpi-users").textContent = `${data.userCount ?? 0} accounts`;
    const blocked = (data.daily || []).reduce((a, b) => a + (b.trackers_blocked || 0), 0);
    $("kpi-blocked").textContent = blocked.toLocaleString();
  } catch {
    // ignore offline worker
  }
}

function populateUI() {
  const u = state.uiConfig;
  if (!u) return;
  $("ui-version").value = u.version || "1.0.0";
  $("ui-theme-name").value = u.theme?.name || "Crimson-Violet Aurora";
  $("ui-accent").value = u.theme?.accent || "#fa1e4e";
  $("ui-accent2").value = u.theme?.accent2 || "#8b5cf6";
  $("ui-bg").value = u.theme?.bg || "#09080e";
  $("ui-greeting").value = u.startPage?.greetingSuffix || "PS Browser";
  $("ui-placeholder").value = u.startPage?.searchPlaceholder || "Ask anything or search the web...";
  $("flag-cloud").checked = u.features?.cloudSync !== false;
  $("flag-ann").checked = u.features?.remoteAnnouncements !== false;
  $("flag-cosmetic").checked = u.features?.cosmeticShield !== false;
  $("flag-pqc").checked = u.features?.pqcTransport !== false;

  $("ov-ui-ver").textContent = `v${u.version}`;
  $("kpi-rules-ver").textContent = `v${state.shieldRules?.version || "1.0.0"}`;
  updatePreview();
}

function updatePreview() {
  const box = $("ui-preview");
  const acc = $("ui-accent").value;
  const acc2 = $("ui-accent2").value;
  const bg = $("ui-bg").value;
  box.style.background = `radial-gradient(circle at 25% 45%, ${acc}33, transparent 55%), radial-gradient(circle at 75% 55%, ${acc2}33, transparent 55%), ${bg}`;
  $("prev-greet").textContent = `Good evening — ${$("ui-greeting").value}`;
  $("prev-search").textContent = $("ui-placeholder").value;
  $("prev-search").style.borderColor = acc2;
}

["ui-accent", "ui-accent2", "ui-bg", "ui-greeting", "ui-placeholder"].forEach((id) => {
  $(id).addEventListener("input", updatePreview);
});

function renderAnnouncements() {
  const list = state.announcements?.announcements || [];
  $("ov-ann-count").textContent = `${list.filter((a) => a.active).length} active`;
  $("ann-list").innerHTML = list
    .map(
      (a, i) => `
    <div class="list-item">
      <div>
        <strong>[${a.badge}] ${a.title}</strong>
        <div class="subtitle">${a.message}</div>
      </div>
      <div class="row-actions" style="margin:0">
        <button class="btn-ghost" onclick="toggleAnn(${i})">${a.active ? "Disable" : "Enable"}</button>
        <button class="btn-ghost" onclick="removeAnn(${i})">Delete</button>
      </div>
    </div>`
    )
    .join("");
}

window.toggleAnn = (i) => {
  state.announcements.announcements[i].active = !state.announcements.announcements[i].active;
  renderAnnouncements();
};
window.removeAnn = (i) => {
  state.announcements.announcements.splice(i, 1);
  renderAnnouncements();
};

function renderShield() {
  const domains = state.shieldRules?.trackerDomains || [];
  $("shield-version").value = state.shieldRules?.version || "2.4.18";
  $("ov-shield-count").textContent = `${domains.length} domains`;
  $("shield-domains").innerHTML = domains
    .map((d, i) => `<span class="chip">${d}<button onclick="removeDomain(${i})">×</button></span>`)
    .join("");
}

window.removeDomain = (i) => {
  state.shieldRules.trackerDomains.splice(i, 1);
  renderShield();
};

function renderShortcuts() {
  const list = state.shortcuts?.shortcuts || [];
  $("ov-sd-count").textContent = `${list.length} shortcuts`;
  $("sd-list").innerHTML = list
    .map(
      (s, i) => `
    <div class="list-item">
      <div><strong>${s.title}</strong> — <span class="subtitle">${s.url}</span></div>
      <button class="btn-ghost" onclick="removeShortcut(${i})">Remove</button>
    </div>`
    )
    .join("");
}

window.removeShortcut = (i) => {
  state.shortcuts.shortcuts.splice(i, 1);
  renderShortcuts();
};

async function publishToGitHub(filePath, contentObj) {
  if (!state.cfg.pat) {
    showToast("Set your GitHub PAT in CDN & Worker Setup first!");
    return;
  }
  const apiUrl = `https://api.github.com/repos/${state.cfg.repo}/contents/remote/${filePath}`;
  const headers = {
    Authorization: `Bearer ${state.cfg.pat}`,
    Accept: "application/vnd.github+json",
    "Content-Type": "application/json",
  };
  let sha = undefined;
  const existing = await fetch(apiUrl, { headers });
  if (existing.ok) {
    const data = await existing.json();
    sha = data.sha;
  }
  const jsonText = JSON.stringify(contentObj, null, 2) + "\n";
  const b64 = btoa(unescape(encodeURIComponent(jsonText)));

  const put = await fetch(apiUrl, {
    method: "PUT",
    headers,
    body: JSON.stringify({
      message: `remote: update ${filePath} from Admin Panel`,
      content: b64,
      sha,
    }),
  });
  if (!put.ok) {
    const err = await put.text();
    showToast("Publish failed: " + err.slice(0, 80));
    return;
  }
  // Purge jsDelivr edge cache
  fetch(`https://purge.jsdelivr.net/gh/${state.cfg.repo}@main/remote/${filePath}`).catch(() => {});
  showToast(`Published ${filePath} to jsDelivr CDN!`);
}

$("btn-publish-ui").addEventListener("click", () => {
  const payload = {
    version: $("ui-version").value.trim() || "1.0.1",
    updatedAt: new Date().toISOString(),
    channel: "stable",
    theme: {
      name: $("ui-theme-name").value.trim(),
      accent: $("ui-accent").value,
      accent2: $("ui-accent2").value,
      bg: $("ui-bg").value,
      panelBg: "rgba(18, 16, 28, 0.72)",
      glowIntensity: 1.0,
    },
    startPage: {
      greetingSuffix: $("ui-greeting").value.trim(),
      searchPlaceholder: $("ui-placeholder").value.trim(),
      showQuickNotes: true,
      showPrivacyShield: true,
      showSpeedDial: true,
    },
    features: {
      cloudSync: $("flag-cloud").checked,
      remoteAnnouncements: $("flag-ann").checked,
      cosmeticShield: $("flag-cosmetic").checked,
      pqcTransport: $("flag-pqc").checked,
    },
  };
  publishToGitHub("ui-config.json", payload);
});

$("btn-add-ann").addEventListener("click", () => {
  const title = $("ann-title").value.trim();
  const message = $("ann-msg").value.trim();
  if (!title || !message) return;
  state.announcements.announcements.unshift({
    id: "ann-" + Date.now(),
    active: true,
    badge: $("ann-badge").value.trim() || "NEW",
    title,
    message,
    actionLabel: $("ann-action-label").value.trim() || "OK",
    action: $("ann-action").value,
    dismissible: true,
  });
  $("ann-title").value = "";
  $("ann-msg").value = "";
  renderAnnouncements();
});

$("btn-publish-ann").addEventListener("click", () => {
  state.announcements.updatedAt = new Date().toISOString();
  publishToGitHub("announcements.json", state.announcements);
});

$("btn-add-domain").addEventListener("click", () => {
  const dom = $("shield-new-domain").value.trim().toLowerCase();
  if (!dom) return;
  if (!state.shieldRules.trackerDomains.includes(dom)) {
    state.shieldRules.trackerDomains.push(dom);
  }
  $("shield-new-domain").value = "";
  renderShield();
});

$("btn-publish-shield").addEventListener("click", () => {
  state.shieldRules.version = $("shield-version").value.trim() || "2.4.19";
  state.shieldRules.updatedAt = new Date().toISOString();
  publishToGitHub("shield-rules.json", state.shieldRules);
});

$("btn-add-sd").addEventListener("click", () => {
  const title = $("sd-title").value.trim();
  const url = $("sd-url").value.trim();
  if (!title || !url || state.shortcuts.shortcuts.length >= 6) return;
  state.shortcuts.shortcuts.push({ title, url, color: $("sd-color").value });
  $("sd-title").value = "";
  $("sd-url").value = "";
  renderShortcuts();
});

$("btn-publish-sd").addEventListener("click", () => {
  state.shortcuts.updatedAt = new Date().toISOString();
  publishToGitHub("shortcuts.json", state.shortcuts);
});

$("btn-save-cfg").addEventListener("click", () => {
  state.cfg.repo = $("cfg-repo").value.trim();
  state.cfg.pat = $("cfg-gh-pat").value.trim();
  state.cfg.workerUrl = $("cfg-worker-url").value.trim();
  state.cfg.adminSecret = $("cfg-admin-secret").value.trim();
  localStorage.setItem("psb_repo", state.cfg.repo);
  localStorage.setItem("psb_gh_pat", state.cfg.pat);
  localStorage.setItem("psb_worker_url", state.cfg.workerUrl);
  localStorage.setItem("psb_admin_secret", state.cfg.adminSecret);
  showToast("Saved connection settings");
  loadAllRemote();
});

$("btn-refresh").addEventListener("click", loadAllRemote);

$("cfg-repo").value = state.cfg.repo;
$("cfg-gh-pat").value = state.cfg.pat;
$("cfg-worker-url").value = state.cfg.workerUrl;
$("cfg-admin-secret").value = state.cfg.adminSecret;
loadAllRemote();
