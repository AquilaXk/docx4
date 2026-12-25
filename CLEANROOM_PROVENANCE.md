# docx4 Clean-Room Provenance & Anti-Plagiarism Attestation

- **Project**: `docx4` — Pure-Rust Clean-Room ECMA-376 WordprocessingML (`.docx`) & CFBF Binary (`.doc`) Layout & Editor Engine
- **License**: `MIT OR Apache-2.0`
- **Clean-Room Methodology**: Two-Stage Specification-Driven Clean-Room Implementation
  1. **Specification Stage**: Mathematical layout rules, security ceilings, style inheritance precedence, and round-trip invariants were derived strictly from public specifications (`ECMA-376` Parts 1, 2, and 4; `[MS-OI29500]`; `[MS-DOCX]`; `[MS-DOC]`; `[MS-CFB]`; `[MS-OFFCRYPTO]`; OpenType `OS/2` & `hhea` specification; Unicode `UAX #9`, `UAX #14`, `UAX #29`, `UAX #50`; PDF 1.7 / ISO 32000-1; and public empirical conformance reports).
  2. **Implementation Stage**: All 33 Rust workspace crates were authored 100% from scratch in clean-room isolation with zero copy-pasting, zero translation, zero external Cargo dependencies, and zero direct code lifting from any external repository.
  3. **Excluded / Never-Inspected Copyleft Codebases**:
     - All `GPL-*`, `LGPL-*`, `AGPL-3.0`, and `MPL-2.0` office suite engines, document servers, and browser editor codebases are strictly excluded and never inspected during implementation.
