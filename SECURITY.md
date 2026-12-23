# Security Policy

## Supported Versions

Security fixes are applied to the latest release on the `main` branch.

| Version | Supported |
| :--- | :--- |
| `0.0.x` | Yes |

## Security Architecture

Exalted-UI is designed to minimize attack surface while running alongside Path of Exile 2:

- **Zero memory access / zero injection:** Never opens the game process handle or hooks DirectX/Vulkan.
- **Zero shell execution on external URLs:** External links validate `https://` or `http://` schemes, reject control characters, and use native `ShellExecuteW` on Windows / `xdg-open` on Linux without shell parsing.
- **Hardened self-updater:**
  - Enforces strict HTTPS host pinning (`github.com/canarybuilds/Exalted-UI/`, `objects.githubusercontent.com`, `release-assets.githubusercontent.com`) and rejects `@` userinfo spoofing.
  - Verifies SHA-256 checksums when `.sha256` release assets are present and checks ELF/PE magic bytes before replacing the binary.
  - Sanitizes remote filenames and pre-scans `.tar.gz` archives to block Zip-Slip / path traversal.
- **Local secrets hygiene:** Optional AI advisor API keys are stored atomically with owner-only permissions (`0600` on Unix) and are only sent over HTTPS (or loopback `127.0.0.1` / `localhost`).
- **Optional Path of Exile 2 session isolation (`src/poe_auth.rs`):**
  - **100% opt-in & anonymous browsing by default:** Routine Price Checks (`Ctrl + D`) and Market Searches (`Ctrl + S`) never attach session cookies. A session is only used when the player explicitly clicks **Hideout** on an Instant Buyout listing after reading and accepting the mandatory **Privacy & Security Notice**.
  - **No password collection & zero browser bloat:** Sign-in opens `https://www.pathofexile.com/login` inside a temporary, isolated ephemeral window that closes and deletes its temporary profile immediately after sign-in (with an optional masked manual paste fallback that blocks clipboard copy and zeroizes memory on close).
  - **OS-level local protection & memory zeroization:** Encrypted at rest on Windows using user-bound Windows DPAPI (`CryptProtectData` / `CryptUnprotectData` with application entropy) and stored on Linux via the desktop Secret Service keyring (`secret-tool`) or strict owner-only (`0600`) local file. In-memory session buffers zeroize on `Drop` and always format as `[REDACTED]` in `Debug` output.
  - **Hard domain lock:** `is_poe_session_allowed_url` restricts cookies strictly to `https://www.pathofexile.com/api/trade2/...` — hard-blocked from economy, wiki, CDN, GitHub, stdout logs, error banners, and bug reports.
- **Cryptographic release build provenance:** Official GitHub Release artifacts (`.exe`, `.zip`, `.tar.gz`) carry GitHub Actions build provenance attestations (`actions/attest-build-provenance`), verifiable via `gh attestation verify <file> --repo canarybuilds/Exalted-UI`.
- **Bounded network reads & sanitized cache paths:** External API and icon fetches enforce strict host allowlists, payload size caps, and sanitized cache keys.

## Reporting a Vulnerability

If you discover a security vulnerability in Exalted-UI, **please do not open a public GitHub issue** with exploit details.

Instead, report it privately via **GitHub Security Advisories** on [canarybuilds/Exalted-UI](https://github.com/canarybuilds/Exalted-UI/security/advisories/new) or contact us through [canarybuilds.com](https://canarybuilds.com).

Please include:
- A clear description of the vulnerability and potential impact
- Steps to reproduce or a minimal proof of concept
- Affected OS (Linux / Windows) and Exalted-UI version

We aim to acknowledge reports within 48 hours and release a fix as quickly as possible.
