# Third-Party Notices

`docx4` itself has **0** external Cargo crate dependencies (`Cargo.lock` contains workspace crates only).
The following permissively licensed third-party assets and black-box test corpus fixtures are bundled under `assets/fonts/` and `tests/corpus/`:

## Fonts (`assets/fonts/`)

1. **Carlito** (`Carlito-Regular.ttf`, `Carlito-Bold.ttf`, `Carlito-Italic.ttf`, `Carlito-BoldItalic.ttf`, v1.103)
   - **License**: SIL Open Font License 1.1 (`OFL-1.1`) — full license text in `assets/fonts/OFL-Carlito.txt`
   - **Origin**: Google / Łukasz Dziedzic (metric-compatible sans-serif font family)

2. **Caladea** (`Caladea-Regular.ttf`, `Caladea-Bold.ttf`, `Caladea-Italic.ttf`, `Caladea-BoldItalic.ttf`, v1.002)
   - **License**: Apache License 2.0 (`Apache-2.0`) — notice in `assets/fonts/LICENSE-Caladea.txt`
   - **Origin**: Huerta Tipográfica / Google (metric-compatible serif font family)

3. **Liberation Serif** (`LiberationSerif-Regular.ttf`, `LiberationSerif-Bold.ttf`, `LiberationSerif-Italic.ttf`, `LiberationSerif-BoldItalic.ttf`, v2.1.5)
   - **License**: SIL Open Font License 1.1 (`OFL-1.1`) — notice in `assets/fonts/OFL-Liberation.txt`
   - **Origin**: Red Hat, Inc. / Google Corporation (metric-compatible serif font family)

## Black-Box Test Corpus (`tests/corpus/`, 454 SHA-256-verified fixtures: 281 `.docx` + 173 `.doc`)

All fixtures are pinned by exact SHA-256 digest in `tests/corpus/MANIFEST.sha256.tsv`:

1. **docx4 Clean-Room ECMA-376 Vectors (`tests/corpus/docx4_cleanroom/` — 1 `.docx`)**
   - **License**: `MIT OR Apache-2.0`
   - **Content**: Clean-room ECMA-376 OMML math equations vector (`omml_equations.docx`).

2. **Apache POI (`tests/corpus/poi_word_samples/` — 131 `.docx`, `tests/corpus/apache_poi_doc/` — 173 `.doc`/`.DOC`)**
   - **Upstream**: `https://github.com/apache/poi`
   - **Pinned Commit (`test-data/document/` complete `.docx` & `.doc` corpus)**: `ae74620de8a828f4ec1466773bfb52202a3bc433`
   - **License**: `Apache-2.0`
   - **Copyright**: Copyright The Apache Software Foundation

2. **docx-rs (`tests/corpus/docx_rs_samples/` — 73 `.docx`)**
   - **Upstream**: `https://github.com/bokuweb/docx-rs`
   - **License**: `MIT`
   - **Copyright**: Copyright (c) bokuweb and contributors

3. **python-docx (`tests/corpus/word_real_samples/` — 46 `.docx`)**
   - **Upstream**: `https://github.com/python-openxml/python-docx`
   - **License**: `MIT`
   - **Copyright**: Copyright (c) Steve Canny and contributors

4. **wordcraft calibration vectors (`tests/corpus/wordcraft_calibration/` — 30 `.docx`)**
   - **Upstream**: `https://github.com/storytold/wordcraft`
   - **License**: `MIT OR Apache-2.0`
   - **Copyright**: Copyright (c) storytold / wordcraft contributors

## Proofing Dictionary Data

- **SCOWL / Hunspell English wordlist stems** (`crates/docx4-proof/src/embedded_en_us.rs`)
  - **License**: Permissive MIT/BSD-like SCOWL license (no copyleft).
