# Security Policy

## Supported Versions

Security fixes are maintained for the latest minor release series on `main`:

| Version | Supported |
| :--- | :--- |
| `0.7.x` | Yes |
| `< 0.7.0` | No |

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities.

Instead, report vulnerabilities privately via **GitHub Security Advisories** ("Report a vulnerability" under the repository's **Security** tab) with:

- A concise description of the affected crate, parser, or WebAssembly surface.
- Minimal reproduction input (e.g., malformed `.docx`, `.doc`, image, font, or MessagePort payload) and expected vs. observed behavior.
- Any relevant stack trace, panic, memory-amplification ratio, or origin-validation bypass details.

## Response Timeline

- **Acknowledgment**: within 72 hours of receipt.
- **Triage & severity assessment**: within 7 days.
- **Fix & coordinated disclosure**: target within 30 days for `HIGH` / `CRITICAL` findings, with a regression test added to the test suite upon release.

## Security Architecture

`docx4` is designed for hostile, untrusted document inputs:

- `#![forbid(unsafe_code)]` across all native workspace crates (`0` `unsafe` blocks across all targets, including `wasm32-unknown-unknown`).
- Zero external Cargo dependencies and zero runtime JavaScript dependencies.
- Fail-Closed ZIP64 central-directory preflight, streaming decompression-ratio budgets, XML DTD/entity-expansion rejection, nesting-depth caps, pixel/allocation caps, SSRF/external-beacon quarantine, and origin-checked `MessagePort` embed handshakes.
- Automated Trivy, Semgrep, and SonarCloud scanning in CI (`.github/workflows/security.yml` and `.github/workflows/ci.yml`).
