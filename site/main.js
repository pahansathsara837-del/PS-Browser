const REPO = 'pahansathsara837-del/PS-Browser';

const img = document.getElementById('showcase-img');
document.querySelectorAll('.sc-tab').forEach((btn) => {
  btn.addEventListener('click', () => {
    document.querySelectorAll('.sc-tab').forEach((b) => b.classList.remove('active'));
    btn.classList.add('active');
    if (img && btn.dataset.shot) img.src = btn.dataset.shot;
  });
});

(async function hydrateRelease() {
  try {
    const repoRes = await fetch(`https://api.github.com/repos/${REPO}`);
    if (repoRes.ok) {
      const repoData = await repoRes.json();
      const stars = document.querySelector('[data-stars]');
      if (stars && typeof repoData.stargazers_count === 'number') {
        stars.textContent = repoData.stargazers_count;
      }
    }
    const relRes = await fetch(`https://api.github.com/repos/${REPO}/releases/latest`);
    if (relRes.ok) {
      const rel = await relRes.json();
      const ver = document.querySelector('[data-version]');
      if (ver && rel.tag_name) ver.textContent = `${rel.tag_name} • Premium Edition`;
      const exe = (rel.assets || []).find((a) => a.name.endsWith('.exe'));
      const apk = (rel.assets || []).find((a) => a.name.endsWith('.apk'));
      if (exe) {
        document.querySelectorAll('[data-download]').forEach((el) => { el.href = exe.browser_download_url; });
        const sz = document.querySelector('[data-size]');
        if (sz) sz.textContent = `${exe.name} (${(exe.size / 1048576).toFixed(1)} MB)`;
      }
      if (apk) {
        document.querySelectorAll('[data-download-apk]').forEach((el) => { el.href = apk.browser_download_url; });
        const asz = document.querySelector('[data-apk-size]');
        if (asz) asz.textContent = `${apk.name} (${(apk.size / 1048576).toFixed(1)} MB)`;
      }
    }
  } catch {
    // Keep static fallback links when offline or private repo
  }
})();
