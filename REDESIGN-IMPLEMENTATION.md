# PS Browser — Aurora redesign

What changed in this source tree:

- `windows/ui/` — browser chrome rewritten (index.html, app.css, app.js). Dark, light and system themes, floating icon rail, workspace pills, gradient omnibox, bookmark chips, new start page (clock, ask bar, speed dial with local brand icons, Privacy Shield gauge, Quick Notes checklist), Cloud drawer. Inter and brand icons are served locally over `psb://ui/` (no third-party requests; CSP is `img-src 'self' psb: data:`).
- `windows/setup/` — installer repainted: 808x450 split layout, stepper, owner-drawn controls, double-buffered, DPI aware. Art is `windows/setup/art.bmp`.
- `site/admin/` — Cloud Control Panel rebuilt (Overview, Remote UI & Themes, Announcements, Ad-Block Rules, Speed Dial Defaults, Cloud Sync & Users, Releases).
- `cloud/worker/` — no built-in JWT fallback secret (fails closed), constant-time secret/hash comparison.
- Cloud sign-in now sends a derived login secret instead of the raw password; the vault key never leaves the device. Accounts created with the previous scheme must be re-created.
- Icons: `windows/app/assets/psb.ico`, Android mipmaps, `site/assets/`.

Second pass:
- No seeded demo content: Quick Notes and shortcuts start empty, the sample announcement is inactive, every number comes from real state.
- Start page: your name in the greeting, 12/24 hour clock, date line, show/hide the Shield and Notes cards, click the engine label to switch search engine.
- Quick Notes: double-click to edit, "Clear done", remaining counter.
- Settings: Start page section, Backup (copy / restore through the clipboard), Keyboard shortcuts reference (also in the command bar).
- Installer: Enter installs, Esc cancels, folder path validated, window cannot be closed mid-install.

Build on Windows: `cargo build --release` from `windows/` (setup embeds `target/release/psb.exe`). The Rust changes were written without a Windows toolchain available, so run a build before shipping.

Keep the MIT license and the CREDITS of the upstream project this was derived from.

## Third pass

- Workspaces (Personal / Work / Dev) removed from the UI. The tab panel now lists every tab.
- Extensions: top-bar puzzle button and a Settings section. "Load unpacked" picks a folder with `manifest.json` and loads it through WebView2 (`windows/app/src/extensions.rs`); toggle or remove per extension.
- Start page: the Privacy Shield card is replaced by "Recently visited" (from history, click to open). Shield stays in the address bar and Settings.
- Cloud sync, live updates drawer and remote announcements removed from the app and the Android app. The worker, admin panel and remote JSON are archived in `extras/cloud-archive/`.
- Android: full rewrite (bottom toolbar, tabs sheet, Shield sheet with per-site pause, bookmarks, find in page, desktop site, downloads, fullscreen video, file chooser, permissions, private tabs). No remote config, no third-party favicon lookups.
- Website: redesigned with real screenshots in `site/assets/shots/`.
- Not compiled in this environment: Rust, installer and Kotlin changes need a build before release. Keep the upstream MIT license and credits.
