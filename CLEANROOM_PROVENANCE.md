# docx4 Clean-Room Provenance & Anti-Plagiarism Attestation

- **Project**: `docx4` — Pure-Rust Clean-Room Word (`.docx` / ECMA-376) Layout & Editor Engine
- **License**: `MIT OR Apache-2.0`
- **Clean-Room Methodology**: Two-Stage Specification-Driven Clean-Room Implementation
  1. **Specification Stage**: Mathematical layout rules, security ceilings, style inheritance precedence, and round-trip invariants were derived from public specifications (`ECMA-376` Parts 1, 2, and 4; `[MS-OI29500]`; `[MS-DOCX]`; OpenType `OS/2` & `hhea` specification; Unicode `UAX #14` & `UAX #29`; and public empirical reports at `benchmarks.law/editors-trial`).
  2. **Implementation Stage**: All Rust crates (`docx4-units`, `docx4-xml`, `docx4-opc`, `docx4-model`, `docx4-style`, `docx4-layout`, `docx4-session`) were authored 100% from scratch in clean-room isolation with zero copy-pasting, zero translation, and zero direct code lifting from any external repository.
  3. **Excluded / Never-Inspected Copyleft Repositories**:
     - `ONLYOFFICE/DocumentServer` & `ONLYOFFICE/sdkjs` (`AGPL-3.0`)
     - `superdoc/docx-editor` & `superdoc/superdoc-local` (`AGPL-3.0`)
     - `LibreOffice/core` & `CollaboraOnline/online` (`MPL-2.0`)
