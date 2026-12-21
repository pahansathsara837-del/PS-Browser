# PS Browser Security Architecture

- **Password Storage**: Windows Credential Manager integration + Windows Hello unlock; Bitwarden client with local Argon2/PBKDF2 key derivation. Plaintext passwords are never written to disk or cloud.
- **Cloud Sync (E2EE)**: Bookmarks, Quick Notes, and Speed Dial shortcuts are encrypted client-side with `AES-256-GCM` using a `PBKDF2-SHA256` (100,000 iterations) key derived from the user's password before upload to Cloudflare D1.
- **Post-Quantum Cryptography**: `windows/core/src/pqc.rs` implements hybrid `ML-KEM-768 + X25519` key encapsulation + `HKDF-SHA256` + `AES-256-CBC` + `HMAC-SHA256` with unit tests verifying round-trip and tamper rejection.
- **Safe Remote Config**: Remote `ui-config.json` applies only validated CSS variables, text placeholders, and feature flags — arbitrary remote JavaScript execution is never permitted.
- **Privacy Shield**: Real-time tracker blocking, query-parameter stripping (`shared/privacy/tracking-params.json`), redirect debouncing, HTTPS-first upgrades, Global Privacy Control (`Sec-GPC: 1`), cosmetic ad hiding, and cookie banner auto-rejection.
