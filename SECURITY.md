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
- **Bounded network reads & sanitized cache paths:** External API and icon fetches enforce strict host allowlists, payload size caps, and sanitized cache keys.

## Reporting a Vulnerability

If you discover a security vulnerability in Exalted-UI, **please do not open a public GitHub issue** with exploit details.

Instead, report it privately via **GitHub Security Advisories** on [canarybuilds/Exalted-UI](https://github.com/canarybuilds/Exalted-UI/security/advisories/new) or contact us through [canarybuilds.com](https://canarybuilds.com).

Please include:
- A clear description of the vulnerability and potential impact
- Steps to reproduce or a minimal proof of concept
- Affected OS (Linux / Windows) and Exalted-UI version

We aim to acknowledge reports within 48 hours and release a fix as quickly as possible.
