# Changelog — PS Browser Premium Edition

## v3.0 / v0.2.0 (2026-12-21)
- **Aurora Full Redesign**: Crimson-Violet Aurora visual system (`aurora-redesign.css`), frosted glass dock, Bento start page (Clock, Search, Speed Dial, Privacy Shield ring, Quick Notes checklist).
- **Theme Presets & Personalization**: 9 built-in themes (`Crimson-Violet Aurora`, `Aurora Dark`, `Midnight Purple`, `Crimson Night`, `Obsidian`, `Graphite`, `Pure Black`, `Minimal Light`, `Pearl Light`) + live custom accent picker & Settings Search.
- **New Productivity Modules**: Dedicated History Manager (`#history`), Share QR Code modal (`#qr-modal`), Reader Mode (`F9`), Page Screenshot (`Ctrl+Shift+X`), Download Manager (`Ctrl+J`), Bookmarks (`Ctrl+D`), Workspaces (`Personal`, `Work`, `Dev`).
- **PS Browser Cloud & Live UI**:
  - `remote/*.json` served via GitHub + jsDelivr Global CDN (`ui-config.json`, `announcements.json`, `shortcuts.json`, `shield-rules.json`).
  - `cloud/worker/` Cloudflare Worker + D1 SQLite backend (`https://psb-cloud-worker.vinecity.workers.dev`) with PBKDF2-SHA256 + HMAC-SHA256 JWT auth and client-side AES-256-GCM E2EE vault sync.
  - `site/admin/` Cloud Control Panel hosted on Cloudflare Pages (`https://ps-browser-admin.pages.dev/admin/`).
- **Post-Quantum Cryptography**: Hybrid `ML-KEM-768 + X25519 + HKDF-SHA256` transport module in `windows/core/src/pqc.rs`.
- **Installer & Android**: White 3-step Fluent GUI installer (`PSBrowser-Setup.exe`) and Android Kotlin app (`android/`) sharing `shared/` privacy/shield rules and jsDelivr live config.
