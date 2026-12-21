const DEFAULT_SD = [
  { name: 'YouTube', url: 'https://www.youtube.com' },
  { name: 'GitHub', url: 'https://github.com' },
  { name: 'Google', url: 'https://www.google.com' },
  { name: 'ChatGPT', url: 'https://chatgpt.com' },
  { name: 'Figma', url: 'https://www.figma.com' },
  { name: 'Reddit', url: 'https://www.reddit.com' },
];

const DEFAULT_NOTES = [
  { text: 'Pin daily sites to Speed Dial', done: false },
  { text: 'Add PS Browser to iPhone Home Screen', done: false },
];

function updateClock() {
  const d = new Date();
  document.getElementById('clock').textContent = d.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', hour12: false });
  const h = d.getHours();
  const part = h < 12 ? 'Good morning' : h < 18 ? 'Good afternoon' : 'Good evening';
  document.getElementById('greet').textContent = `${part} — PS Browser`;
}
updateClock();
setInterval(updateClock, 15000);

if (window.navigator.standalone) {
  const tip = document.getElementById('install-tip');
  if (tip) tip.hidden = true;
}

document.getElementById('ws-pills').addEventListener('click', (e) => {
  const b = e.target.closest('.ws');
  if (!b) return;
  document.querySelectorAll('.ws').forEach((x) => x.classList.remove('on'));
  b.classList.add('on');
});

document.getElementById('search-form').addEventListener('submit', (e) => {
  e.preventDefault();
  const val = document.getElementById('q').value.trim();
  if (!val) return;
  const looksUrl = /^https?:\/\//i.test(val) || (!val.includes(' ') && val.includes('.'));
  const target = looksUrl ? (/^https?:\/\//i.test(val) ? val : `https://${val}`) : document.getElementById('engine').value + encodeURIComponent(val);
  window.location.href = target;
});

function getSD() {
  try { return JSON.parse(localStorage.getItem('psb_ios_sd')) || DEFAULT_SD; } catch { return DEFAULT_SD; }
}
function renderSD() {
  const list = getSD();
  document.getElementById('sd-grid').innerHTML = list.map((s) =>
    `<a class="sd-tile" href="${s.url}"><span class="sd-ico">${(s.name || '?')[0].toUpperCase()}</span><span>${s.name}</span></a>`
  ).join('');
}
document.getElementById('add-sd').addEventListener('click', () => {
  const list = getSD();
  if (list.length >= 6) return alert('Maximum 6 shortcuts');
  const name = prompt('Shortcut name:');
  const url = prompt('URL (https://...):');
  if (!name || !url) return;
  list.push({ name: name.trim(), url: /^https?:\/\//i.test(url) ? url.trim() : `https://${url.trim()}` });
  localStorage.setItem('psb_ios_sd', JSON.stringify(list));
  renderSD();
});
renderSD();

function getNotes() {
  try { return JSON.parse(localStorage.getItem('psb_ios_notes')) || DEFAULT_NOTES; } catch { return DEFAULT_NOTES; }
}
function renderNotes() {
  const list = getNotes();
  document.getElementById('notes').innerHTML = list.map((n, i) =>
    `<li class="${n.done ? 'done' : ''}" data-i="${i}"><span class="chk">${n.done ? '✓' : ''}</span><span>${n.text}</span></li>`
  ).join('');
}
document.getElementById('notes').addEventListener('click', (e) => {
  const li = e.target.closest('li[data-i]');
  if (!li) return;
  const list = getNotes();
  list[Number(li.dataset.i)].done = !list[Number(li.dataset.i)].done;
  localStorage.setItem('psb_ios_notes', JSON.stringify(list));
  renderNotes();
});
document.getElementById('add-note').addEventListener('click', () => {
  const text = prompt('New quick note:');
  if (!text || !text.trim()) return;
  const list = getNotes();
  list.push({ text: text.trim(), done: false });
  localStorage.setItem('psb_ios_notes', JSON.stringify(list));
  renderNotes();
});
renderNotes();

// Pull remote Aurora theme tokens from jsDelivr CDN
fetch(`https://cdn.jsdelivr.net/gh/pahansathsara837-del/PS-Browser@main/remote/ui-config.json?t=${Math.floor(Date.now() / 60000)}`)
  .then((r) => (r.ok ? r.json() : null))
  .then((u) => {
    if (!u || !u.theme) return;
    if (u.theme.accent) document.documentElement.style.setProperty('--accent', u.theme.accent);
    if (u.theme.accent2) document.documentElement.style.setProperty('--accent2', u.theme.accent2);
  })
  .catch(() => {});
