# docx4 Architecture Specification

`docx4` is a self-contained, zero-external-dependency pure-Rust and WebAssembly document engine implementing ECMA-376 WordprocessingML (`.docx`) and legacy `[MS-DOC]` CFBF binary (`.doc`) processing across **33 acyclic workspace crates**.

## 1. Crate Dependency DAG

```
L0 Containers & XML    docx4-units, docx4-flate, docx4-cfb, docx4-xml, docx4-opc, docx4-crypto
                              │
L1 Validation & Model  docx4-validate, docx4-model, docx4-style, docx4-numbering, docx4-fields
                              │
L2 Graphics & Shaping  docx4-ttf, docx4-shaping, docx4-proof, docx4-image, docx4-metafile,
                       docx4-drawing, docx4-chart, docx4-omml, docx4-docbin, docx4-formats
                              │
L3 Layout & Rendering  docx4-layout, docx4-render (PNG + SVG 1.1 + render-diff), docx4-pdf
                              │
L4 Engine & Query      docx4-query, docx4-collab, docx4-session, docx4-engine
                              │
L5 Facade & Interfaces docx4, docx4-mcp, docx4-zotero, docx4-cli (19 subcommands), docx4-wasm (32 exports)
```

## 2. Core Specifications & Standards

- **Containers & Security**: ECMA-376 Part 2 (OPC), ZIP64 LFH/CD equivalence, `[MS-CFB]` v3/v4, `[MS-OFFCRYPTO]` Agile 4.4 / Standard 4.2, W3C Exc-C14N, XML-DSig.
- **WordprocessingML & Legacy Binary**: ECMA-376 Parts 1 & 4 (Transitional & Strict), `[MS-OI29500]`, `[MS-DOCX]`, `[MS-DOC]` (`nFib >= 0x00C1` and legacy 6.0/95).
- **Typography & Internationalization**: OpenType (`sfnt`, `ttcf`, `glyf`, `CFF `, `GSUB`, `GPOS`, `MATH`, `COLR`/`CPAL`, WOFF 1.0, ODTTF), Unicode `UAX #9` (BiDi), `UAX #14` (line breaking), `UAX #29` (graphemes), `UAX #50` (vertical orientation).
- **Rendering & Export**: Analytical 4× sub-scanline AA tile-pool rasterizer (`0-LSB` deterministic), SVG 1.1 vector export, PDF 1.7 (ISO 32000-1) with TrueType/CFF subsetting, `/ToUnicode`, ICC v2.1 sRGB `/OutputIntents`, AcroForm, PDF/UA-1, and PDF/A-2b validation.

## 3. Detailed Phase & Benchmark References

- [Core Engine Parity Plan](CORE_ENGINE_100_PARITY_PLAN.md)
- [Phase 2 Architecture & Benchmarks](PHASE2_ARCHITECTURE_AND_BENCHMARKS.md)
- [Phase 3 Collaboration, IME & Hit-Testing](PHASE3_COLLAB_IME_AND_HITTEST.md)
- [Phase 4 DrawingML & Office Math (OMML)](PHASE4_DRAWINGML_AND_OMML.md)
- [Phase 5 Performance Parity, ChartML & PDF](PHASE5_PERFORMANCE_PARITY_AND_CHART_PDF.md)
- [Pixel Parity & Determinism Report](PIXEL_PARITY_REPORT.md)
- [Policy Decisions](policy-decisions.md)
