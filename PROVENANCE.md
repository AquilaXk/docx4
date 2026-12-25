# docx4 Specification Provenance & Engineering Attestation

- **Project**: `docx4` — Pure-Rust Spec-Compliant ECMA-376 WordprocessingML (`.docx`) & CFBF Binary (`.doc`) Layout & Editor Engine
- **License**: `MIT OR Apache-2.0`
- **Engineering Methodology**: Specification- and Reference-Informed Independent Implementation
  1. **Specification & Reference Study Stage**: Mathematical layout rules, security ceilings, style inheritance precedence, algorithmic flows, and round-trip invariants are derived from public specifications (`ECMA-376` Parts 1, 2, and 4; `[MS-OI29500]`; `[MS-DOCX]`; `[MS-DOC]`; `[MS-CFB]`; `[MS-OFFCRYPTO]`; OpenType `OS/2` & `hhea` specification; Unicode `UAX #9`, `UAX #14`, `UAX #29`, `UAX #50`; PDF 1.7 / ISO 32000-1; public empirical conformance reports) and study of external reference source code, logic, and algorithms.
  2. **Independent Implementation Stage**: All 33 Rust workspace crates are authored independently from scratch with zero copy-pasting, zero direct translation, zero mechanical porting, zero external Cargo dependencies, and zero direct code lifting from any external repository.
  3. **No Copyleft Code Copying**:
     - Code from `GPL-*`, `LGPL-*`, `AGPL-3.0`, `MPL-2.0`, or any other external codebase is never copied, translated, or mechanically ported into `docx4`.
