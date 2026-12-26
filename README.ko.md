<p align="center">
  <img src="assets/docx4-logo.svg" width="80" alt="docx4">
</p>

<h1 align="center">docx4</h1>

<p align="center">
  순수 Rust와 WebAssembly로 만든 무의존 표준 준수 ECMA-376 WordprocessingML(<code>.docx</code>) 및 <code>[MS-DOC]</code> CFBF 바이너리(<code>.doc</code>) 문서 엔진입니다.
</p>

<p align="center">
  <a href="https://github.com/AquilaXk/docx4/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/AquilaXk/docx4/actions/workflows/ci.yml/badge.svg?branch=main&style=flat-square"></a>
  <a href="https://github.com/AquilaXk/docx4/actions/workflows/security.yml"><img alt="Security" src="https://github.com/AquilaXk/docx4/actions/workflows/security.yml/badge.svg?branch=main&style=flat-square"></a>
  <a href="https://github.com/AquilaXk/docx4/releases"><img alt="Release" src="https://img.shields.io/github/v/release/AquilaXk/docx4?include_prereleases&style=flat-square"></a>
  <a href="LICENSE"><img alt="License" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue?style=flat-square"></a>
  <a href="https://github.com/sponsors/AquilaXk"><img alt="GitHub Sponsors" src="https://img.shields.io/github/sponsors/AquilaXk?style=flat-square&logo=githubsponsors&label=Sponsors"></a>
</p>

<p align="center">
  <a href="#빠른-시작"><b>빠른 시작</b></a> ·
  <a href="#api-및-cli"><b>API 및 CLI</b></a> ·
  <a href="#벤치마크-및-시각-패리티"><b>벤치마크</b></a> ·
  <a href="#아키텍처"><b>아키텍처</b></a> ·
  <a href="#문서"><b>문서</b></a> ·
  <a href="README.md">English</a> | <b>한국어</b>
</p>

`docx4`는 **외부 Rust 크레이트 0개**, **런타임 JavaScript 의존성 0개**로 `.docx`와 레거시 `.doc` 문서를 파싱, 검증, 조판, 편집, 래스터화, 내보내기합니다. 워크스페이스는 **33개 순수 Rust 크레이트**(모든 타깃 `unsafe` 블록 `0`개, `Cargo.lock` 외부 의존성 `0`개)로 구성하며, `crates.io` 배포용 Rust 라이브러리 워크스페이스, 19개 하위 명령을 갖춘 네이티브 CLI, 비공개 로컬 WebAssembly 브라우저 스튜디오(`web/`)를 제공합니다.

## 주요 기능

- **무의존 순수 Rust.** `Cargo.lock`에 외부 크레이트가 없으며, 네이티브 크레이트 32개 전체에 `#![forbid(unsafe_code)]`를 적용합니다(`docx4-wasm`은 `cfg_attr(not(target_arch = "wasm32"), forbid(unsafe_code))`이며 모든 타깃에서 `unsafe` 블록 0개). 프로덕션 코드에 `.unwrap()`·`.expect()`·`todo!()`와 `pub fn -> Result<_, String>`이 없고, 에러 타입 39개 모두 `#[non_exhaustive]`입니다.
- **실패 닫힘 OPC, 전체 다중 파트 저장, SWAR XML, 암호화.** 순수 Rust RFC 1951/1950 DEFLATE/zlib(`docx4-flate`)과 OLE2/CFB(`docx4-cfb`), ZIP64 LFH/CD 일치 검사와 겹침 탐지, 스트리밍 압축비 한도, SSRF·외부 비콘 격리(`Docx::warnings()`), `document`·`styles`·`settings`·`numbering`·`headers`/`footers`·`footnotes`/`endnotes`·`comments` 변경 파트 직렬화와 엄격한 `[Content_Types].xml`/`.rels` 무결성(`save_bytes()`), `hyperlink`·`fldSimple`·`sdt`·`smartTag` 타입 AST 편집, 8바이트 `u64` SWAR UTF-8·XML 1.0 구분자 스캐너, W3C Exc-C14N, Merkle DOM 비교·패치, 필수 `<dataIntegrity>` 검증과 크로스플랫폼 CSPRNG를 갖춘 `[MS-OFFCRYPTO]` Agile 4.4 / Standard 4.2 암호화, SARIF 2.1.0 출력과 국소 자동 복구 기반 ECMA-376 적합성 검증(`Docx::validate_bytes_with_profile`)을 제공합니다.
- **레거시 `[MS-DOC]` 바이너리 엔진과 양방향 포맷 변환.** `nFib >= 0x00C1`(97–2003) 및 구버전 `nFib < 0x00C1`(6.0/95) FIB, CLX/피스 테이블(`Prm0`/`Prm1`), FKP `PAPX`/`CHPX`/`SEPX`/`TAPX`, SPRM, `STSH`, `PlfLst`/`PlfLfo`, Escher/OfficeArt, Binary RC4 / CryptoAPI RC4 복호화, `.doc` 변환을 구현했습니다. SHA-256으로 고정한 **454개 코퍼스**(`281`개 `.docx` + `173`개 `.doc`)에서 패닉 0건, `.doc` 173건 전체 명시 분류(`162`건 정상 변환 + `3`건 암호화 + `8`건 손상·95 이전 문서 실패 닫힘 거부)를 검증했습니다.
- **조판, 셰이핑, 폰트 로딩, 교정, 증분 레이아웃.** 22개 레이아웃 하위 시스템을 연결했습니다. UAX #14 줄바꿈, CJK 금칙 처리, UAX #9 BiDi, 아랍어·시리아어·응코어 연결과 카시다, 인딕·동남아·한글 셰이핑, UAX #50 세로쓰기 `tbRl`, 루비, Liang 하이픈 트라이, Knuth-Plass 줄바꿈, 첫 글자 장식, 균형 다단, 각주·미주, `w:trHeight`/`tblHeader`/`cantSplit`/`vMerge` 표 분할, 부동 개체 둘러싸기 다각형, Linux·macOS·Windows 시스템 폰트 탐색과 ECMA-376 Part 2 내장 `.odttf` 폰트 난독화 해제, 64비트 스타일 상속 마스크, 접두·접미 COW 증분 재배치(200문단 기준 말단 재배치 중앙값 `2.79 us`)를 지원합니다. `docx4-proof`에는 Hunspell 형태소 분석, BK-트리 + QWERTY 후보 정렬, 한글 자모·받침 음운·조사·띄어쓰기 검사, 영어 문법 규칙이 들어 있습니다.
- **DrawingML, ChartML/ChartEx, OMML, 4x AA 래스터화, SVG 1.1, PDF 1.7.** 17연산 ECMA-376 가이드 수식 VM, 프리셋 도형 평가기, Hanan 격자 A\* 직교 커넥터 경로 탐색, SmartArt 레이아웃 솔버 9종, ChartML/ChartEx 통계 추세선과 축, OpenType `MATH` 상수 기반 TeX 방식 OMML 수식, 순수 Rust 4x AA 타일 풀 래스터라이저(1T/4T/8T 풀 간 `0-LSB` 결정성, Morton 글리프 아틀라스, `COLR`/`CPAL`, EMF/EMF+/WMF/PICT), 순수 Rust SVG 1.1 벡터 내보내기, 내장 `render-diff` 시각 비교기(불일치율·MAE·RMSE·PSNR·8x8 SSIM·diff PNG), TrueType/CFF 서브셋·`/ToUnicode`·ICC v2.1 sRGB `/OutputIntents`·AcroForm·PDF/UA-1 및 PDF/A-2b 검증을 포함한 바이트 재현형 PDF 1.7 내보내기를 제공합니다.
- **WebAssembly 엔진과 로컬 브라우저 스튜디오 (`web/`).** 결정적 `wasm32-unknown-unknown` `cdylib`(`docx4_create_sample` 포함 C-ABI 32개 내보내기, `--remap-path-prefix`로 호스트 경로 0개), Canvas2D·WebGPU 렌더러, React·Vue·Custom Element 어댑터, 출처 검증(`isUsableParentOrigin`)을 거치는 MessagePort 호스트 셸 임베드 RPC, `host-fonts-v1`, 실패 닫힘 `PROVENANCE.json`, 네이티브 CLI 렌더 대비 **100% `0-LSB` 픽셀 일치**를 제공합니다.
- **비용 기반 쿼리 최적화기와 명령 엔진.** `DocQueryOptimizer`가 비용 모델에 따라 `LinearScan`, `Bloom256FilterScan`, `InvertedIndexPushdown`(Okapi BM25), `IntervalTreeRangeLookup`, `SpatialGridLookup`, `CachedStyleLookup` 중 최적 경로를 고르고 `explain_plan()` 진단을 반환합니다. `docx4-engine`은 등록된 명령 `688/688`건을 모두 처리하며(`UnsupportedCommand` 0건), 빌더 API, 트랜잭션 `EditSession`, Myers LCS 비교·3-way 병합, WCAG 2.1 AA / PDF/UA-1 접근성 검사, `render_template`을 제공합니다.

## 지원 포맷 및 출력

| 포맷 / 출력 | 읽기 | 쓰기 | 렌더링 | 비고 / 표준 |
| :--- | :---: | :---: | :---: | :--- |
| **OOXML `.docx`** (Transitional & Strict) | 지원 | 지원 | 지원 | ECMA-376 Parts 1, 2 & 4; ZIP64 LFH/CD 사전 검사, `[MS-OFFCRYPTO]` Agile 4.4 / Standard 4.2, 국소 복구 |
| **레거시 바이너리 `.doc`** (6.0 / 95 / 97–2003) | 지원 | — | 지원 | `[MS-CFB]` + `[MS-DOC]` FIB/CLX/FKP/SPRM/STSH/OfficeArt, Binary & CryptoAPI RC4, `.doc -> .docx` 변환 |
| **Flat OPC XML 및 WordML 2003** | 지원 | 지원 | 지원 | 단일 XML `pkg:package` 및 구버전 XML 양방향 변환 |
| **ODT / RTF / HTML5 / GFM Markdown** | 지원 | 지원 | 지원 | 표·스타일·목록·UTF-8/CJK 보존 양방향 변환 |
| **JSON AST / 일반 텍스트** | 지원 | 지원 | — | 결정적 `BTreeMap` 정렬 RFC 8259 JSON AST 및 다중 스토리 텍스트 추출 |
| **PNG (4x AA RGBA8) 및 SVG 1.1** | PNG | 지원 | 지원 | 네이티브·WASM `0-LSB` 결정적 래스터라이저, SVG 1.1 벡터 출력, `render-diff` SSIM/PSNR/MAE 비교 |
| **PDF 1.7** (`.pdf`) | — | 지원 | — | 바이트 재현형 ISO 32000-1 출력, TrueType/CFF 서브셋, `/ToUnicode`, ICC sRGB `/OutputIntents`, PDF/UA-1·PDF/A-2b |
| **DrawingML / ChartML / ChartEx / OMML / 메타파일** | 지원 | 지원 | 지원 | 프리셋·커스텀 도형, SmartArt, 통계 차트, TeX 방식 OMML 수식, WMF/EMF/EMF+/PICT, PNG/JPEG/TIFF/GIF/BMP |

## 빠른 시작

네이티브 워크스페이스와 CLI 빌드에는 Rust 1.88 이상(MSRV)이, `web/` 아래 로컬 WebAssembly 브라우저 스튜디오 실행에는 Node.js 24 이상이 필요합니다.

### Rust CLI

```bash
git clone https://github.com/AquilaXk/docx4.git
cd docx4
cargo build --release --locked -p docx4-cli --bin docx4

./target/release/docx4 init-sample -o sample.docx
./target/release/docx4 validate    sample.docx --strict --sarif
./target/release/docx4 render      sample.docx out/pages --dpi 150 --threads 4
./target/release/docx4 export-svg  sample.docx out/svg
./target/release/docx4 pdf         sample.docx out/sample.pdf
./target/release/docx4 bench       sample.docx --iterations 5 --dpi 150 --json
```

### Rust 크레이트 (`crates.io`, 미배포 사전 준비 `0.9`)

```toml
[dependencies]
docx4 = "0.9"
```

### 로컬 WebAssembly 스튜디오 (`web/`)

저장소에서 COOP/COEP와 엄격한 CSP 헤더가 적용된 로컬 브라우저 스튜디오를 바로 띄울 수 있습니다.

```bash
npm run dev   # web/dev-server.mjs 실행
```

로컬 ESM 모듈(`./dist/bridge.js`, `./dist/canvas2d.js`, `./dist/webgpu.js`, `./dist/embed/protocol.js`, `./dist/embed/host-fonts.js` 및 React·Vue·Custom Element 어댑터) 사용법은 [web/README.md](web/README.md)에 있습니다.

## API 및 CLI

Rust 코드에서 문서를 생성, 쿼리, 검증, 내보내기할 수 있습니다.

```rust
use docx4::{DocumentQuery, Docx};

let mut sample = Docx::create_sample()?;
sample.build_secondary_index();
let hits = sample.execute_query(&DocumentQuery::new().with_tables());
let saved = sample.save_bytes()?;
assert!(!hits.hits.is_empty());
assert!(Docx::validate_bytes(&saved).is_word_editable_clean());
# Ok::<(), docx4::DocxDiagnostic>(())
```

실행 가능한 예제(`crates/docx4/examples/`, CI에서 자동 실행 검증):

```bash
DOCX4_FONT_DIR=assets/fonts cargo run --locked -p docx4 --example parse_and_inspect
DOCX4_FONT_DIR=assets/fonts cargo run --locked -p docx4 --example multipart_edit_and_strict_save
DOCX4_FONT_DIR=assets/fonts cargo run --locked -p docx4 --example render_and_export
```

주요 CLI 하위 명령(**총 19개**; `--dpi`, `--password`, `--json`, `--threads`, `--selector` 등 모든 플래그는 인자 위치와 무관하게 동작합니다):

| 명령 | 용도 |
| :--- | :--- |
| `docx4 init-sample -o <out.docx>` | 다중 요소 쇼케이스 `.docx` 생성(제목, 표, DrawingML, ChartML, OMML, 머리글·바닥글) |
| `docx4 validate <in> [--strict] [--json\|--sarif] [--repair <out>]` | ECMA-376 적합성 검증, SARIF 2.1.0 출력 및 국소 자동 복구 |
| `docx4 render <in> <out_dir> [--dpi <n>] [--threads <n>]` | 멀티스레드 `0-LSB` 결정적 PNG 래스터화 |
| `docx4 export-svg <in> <out_dir>` | 포인트 좌표 기반 순수 Rust SVG 1.1 벡터 출력 |
| `docx4 render-diff <a.png> <b.png> [--threshold <pct>] [--diff-out <png>]` | 픽셀 불일치율, MAE, RMSE, PSNR, 8x8 SSIM JSON 보고 및 diff PNG 출력(임계 초과 시 종료 코드 `2`) |
| `docx4 pdf <in> <out.pdf>` / `convert` / `convert-doc` | 바이트 재현형 PDF 1.7 내보내기 및 다중 포맷·레거시 `.doc` 변환 |
| `docx4 diff <a.docx> <b.docx> [--json]` | 구조·정규 XML 변경점 비교 |
| `docx4 inspect` / `info` / `text` / `explain-query` | 레이아웃·스토리 검사, 텍스트 추출, 비용 기반 `BitChunk64` 쿼리 계획 진단 |
| `docx4 bench <in> [--iterations <n>] [--dpi <n>] [--json]` | 파싱, 조판, 인덱스 쿼리, 1페이지 렌더 마이크로벤치마크 |
| `docx4 run <script.json>` / `commands` / `parity` / `mcp` | 688개 명령 배치 실행기, MCP JSON-RPC stdio/TCP 서버, `docx4-zotero` 인용 브리지 |

<details>
<summary>CLI 19개 하위 명령, WASM C-ABI 32개 내보내기 및 로컬 web ESM 11개 전체 목록</summary>

- **CLI (19개):** `init-sample`, `validate`, `inspect`, `render`, `export-svg`, `render-diff`, `pdf`, `diff`, `convert-doc`, `explain-query`, `bench`, `convert`, `info`, `text`, `run`, `commands`, `parity`, `mcp` 및 `docx4-zotero` 인용 브리지 하위 명령.
- **WASM C-ABI 내보내기 (32개):** `memory`, `docx4_abi_version`, `docx4_alloc`, `docx4_dealloc`, `docx4_set_clock_unix_secs`, `docx4_seed_rng`, `docx4_register_font_bytes`, `docx4_font_count`, `docx4_clear_fonts`, `docx4_create_blank`, `docx4_create_sample`, `docx4_open_bytes`, `docx4_close_session`, `docx4_verify_bytes`, `docx4_page_count`, `docx4_render_page_rgba`, `docx4_render_rgba_ptr`, `docx4_render_rgba_width`, `docx4_render_rgba_height`, `docx4_exec_command_json`, `docx4_undo`, `docx4_redo`, `docx4_export_docx`, `docx4_export_pdf`, `docx4_export_html`, `docx4_export_markdown`, `docx4_output_ptr`, `docx4_output_len`, `docx4_get_state_json`, `docx4_read_paragraphs_json`, `docx4_last_error_ptr`, `docx4_last_error_len`.
- **로컬 `web/` ESM 내보내기 (11개):** `.`, `./bridge`, `./canvas2d`, `./webgpu`, `./embed/protocol`, `./embed/host-fonts`, `./adapters/react`, `./adapters/vue`, `./adapters/custom-element`, `./wasm`, `./provenance`. 자세한 내용은 [web/README.md](web/README.md)에 있습니다.

</details>

## 벤치마크 및 시각 패리티

자세한 패리티 측정 절차와 문서별 결과는 [docs/PIXEL_PARITY_REPORT.md](docs/PIXEL_PARITY_REPORT.md)에 기록했습니다.

| 검증 게이트 | 검증 결과 |
| :--- | :--- |
| **네이티브 CLI vs WASM RGBA8 (`0-LSB`)** | 동봉 허용 라이선스 메트릭 폰트(`Carlito`, `Caladea`, `LiberationSerif`) 150 DPI 기준 **100.000% 비트 일치(차이 픽셀 `0`개)** |
| **자체 라운드트립 시각 게이트 (`init-sample`)** | **불일치율 `0.0000%`**, SSIM **`1.000000`**, PSNR **`100.0 dB`** (게이트 `<= 2.0%`) |
| **PDF 1.7 바이트 재현성** | 반복 출력 **바이트 동일** (`cmp -s out1.pdf out2.pdf`) |
| **SHA-256 고정 454개 코퍼스 (`281` `.docx` + `173` `.doc`)** | **패닉 `0`건**, 다중 파트 `save_bytes()` + **핵심 파트 비면제 의미론적 정규 XML diff** + 전 페이지 `0-LSB` 픽셀 검증 + `audit_relationships()` 라운드트립, `.doc` 100% 명시 분류(`162`건 변환 + `3`건 암호화 + `8`건 손상 실패 닫힘) |
| **외부 헤드리스 라운드트립 재오픈 (계층화 52문서)** | **52/52 PASS** (`44` `.docx` + `8` `.doc`), 핵심 파트 정규 XML diff 오류 `0`건, 쪽수 `100%` 일치, `pdftotext` + `pdftoppm` (`최저 .docx SSIM 0.9953`, `최저 .docx IoU 0.9809`), 편집 후 `docx4 run` 재오픈 `3/3` 통과 |
| **외부 헤드리스 참조 래칫 (150 DPI, 계층화 실제 코퍼스 52문서 / 68쪽)** | **Linux CI 실측 (`regression.yml`, Ubuntu `51874961617`)**: `52/52` 쪽수 일치, **`98.98%` W16**, **`0.9670` SSIM**, **`28.08%` FG `<=16`** (`>= 28.0%`), **`48.78%` FG `+/-1px`**, **`0.5068` Ink IoU** (`>= 0.46`), `최저 FG 2.42%` (`>= 2.2%`), `최저 IoU 0.0734` (`>= 0.07`) + 단조 기준선 래칫(`docs/visual-baseline.json`)<br>**macOS 로컬 (Carlito 12문서 CoreText `hhea` 편차 포함)**: `52/52` 쪽수 일치, `98.96%` W16, `0.9651` SSIM, `23.86%` FG `<=16`, `37.48%` FG `+/-1px`, `0.4044` Ink IoU (`최저 FG 3.90%`, `최저 IoU 0.0931`) |
| **증분 말단 재배치 (200문단 기준)** | 접두·접미 COW 재배치 중앙값 **`2.79 us`** (전체 조판과 차이 `0`쪽, CI `<= 2.0x` 5회 중앙값 기준선 게이트 적용) |

<details>
<summary>헤드리스 참조 렌더러 대비 외부 시각 패리티 (150 DPI, 계층화 실제 코퍼스 52개 문서 / 68페이지, 자체 생성물 제외)</summary>

[`scripts/visual_parity_writer.py`](scripts/visual_parity_writer.py)로 계층화된 실제 코퍼스 52개 문서를 헤드리스 참조 렌더러 + `pdftoppm -r 150` 결과와 직접 비교하고 Linux CI에서 평균 하한, 문서별 하한, **및 [`docs/visual-baseline.json`](docs/visual-baseline.json) 대비 단조 회귀 래칫**으로 검증합니다. 플랫폼별 전체 비교와 최악 문서 개선 큐는 [docs/PIXEL_PARITY_REPORT.md](docs/PIXEL_PARITY_REPORT.md)와 [docs/QUALITY_QUEUE.md](docs/QUALITY_QUEUE.md)에 있습니다.

- **쪽수 일치:** Linux CI·macOS 로컬 모두 `52 / 52` (`100%`, 68페이지 비교)
- **Linux CI 강제 실측 (`regression.yml` / `profiles.linux`, Ubuntu `51874961617`):** `98.74%` 정확, `98.98%` `<=16`, **`0.9670` SSIM**, **`28.08%` FG `<=16`** (`>= 28.0%` 게이트), **`48.78%` FG `+/-1px`**, **`0.5068` Ink IoU** (`>= 0.46` 게이트), **`0.5089` FG SSIM** (`최저 SSIM 0.6209`, `최저 W16 92.68%`, `최저 FG 2.42%`, `최저 IoU 0.0734`)
- **macOS 로컬 실측 (`profiles.macos`, Carlito 12문서 CoreText `hhea` 편차 포함):** `98.73%` 정확, `98.96%` `<=16`, **`0.9651` SSIM**, `23.86%` FG `<=16`, `37.48%` FG `+/-1px`, `0.4044` Ink IoU (`최저 SSIM 0.6214`, `최저 W16 92.23%`, `최저 FG 3.90%`, `최저 IoU 0.0931`)

</details>

## 아키텍처

33개 순수 Rust 크레이트가 순환 없는 단방향 DAG를 이룹니다. 컨테이너·암호화 계층(`docx4-flate`, `docx4-cfb`, `docx4-opc`, `docx4-xml`, `docx4-crypto`) 위에 문서 모델과 변환 계층(`docx4-model`, `docx4-docbin`, `docx4-formats`, `docx4-validate`)이 올라가고, 그 위에서 조판·그래픽·렌더링 계층(`docx4-units`, `docx4-ttf`, `docx4-shaping`, `docx4-style`, `docx4-numbering`, `docx4-fields`, `docx4-proof`, `docx4-drawing`, `docx4-chart`, `docx4-omml`, `docx4-metafile`, `docx4-image`, `docx4-layout`, `docx4-render`, `docx4-pdf`)이 동작하며, 마지막으로 엔진·쿼리·세션·협업·CLI·MCP·WebAssembly 인터페이스로 노출합니다. 자세한 계층 구조는 [docs/ARCHITECTURE_SPEC.md](docs/ARCHITECTURE_SPEC.md)에 있습니다.

<details>
<summary>저장소 구조</summary>

```
docx4/
├── assets/
│   ├── docx4-logo.svg          # 프로젝트 SVG 로고
│   └── fonts/                  # 결정적 테스트용 허용 라이선스 Carlito·Caladea·LiberationSerif 폰트
├── crates/
│   ├── docx4/                  # 고수준 Rust SDK, 빌더, 독테스트, 비교·병합, 코퍼스 러너
│   ├── docx4-cli/              # 19개 하위 명령 CLI (init-sample, validate, render, export-svg, render-diff, pdf, bench)
│   ├── docx4-wasm/             # wasm32-unknown-unknown cdylib (C-ABI 32개 내보내기, unsafe 0개)
│   ├── docx4-flate/, docx4-cfb/, docx4-opc/, docx4-xml/, docx4-crypto/, docx4-validate/
│   ├── docx4-model/, docx4-docbin/, docx4-formats/, docx4-units/, docx4-style/, docx4-numbering/
│   ├── docx4-ttf/, docx4-shaping/, docx4-fields/, docx4-proof/, docx4-layout/
│   ├── docx4-drawing/, docx4-chart/, docx4-omml/, docx4-metafile/, docx4-image/
│   ├── docx4-render/, docx4-pdf/
│   └── docx4-query/, docx4-engine/, docx4-session/, docx4-collab/, docx4-mcp/, docx4-zotero/
├── web/                        # 로컬 WebAssembly 스튜디오 & 브라우저 SDK (src/, embed/, dist/, tests/, PROVENANCE.json)
├── tests/corpus/               # SHA-256 고정 454개 허용 라이선스 코퍼스 (MANIFEST.sha256.tsv)
├── scripts/                    # build_all.sh, 구조 위생 감사, 외부 시각 패리티 하네스
├── docs/                       # 아키텍처 명세, 픽셀 패리티 보고서, 정책 결정, 단계별 벤치마크
└── .github/workflows/          # SHA 고정 CI, 보안(Trivy/Semgrep), 회귀, 릴리스
```

</details>

<details>
<summary>워크스페이스 크레이트 및 unsafe 정책 (33개 크레이트, 외부 의존성 0개, unsafe 블록 0개)</summary>

| 계층 | 크레이트 | Unsafe 정책 |
| :--- | :--- | :--- |
| **컨테이너 및 암호화** | `docx4-units`, `docx4-flate`, `docx4-cfb`, `docx4-xml`, `docx4-opc`, `docx4-crypto` | `#![forbid(unsafe_code)]` |
| **검증 및 문서 모델** | `docx4-validate`, `docx4-model`, `docx4-style`, `docx4-numbering`, `docx4-fields`, `docx4-docbin`, `docx4-formats` | `#![forbid(unsafe_code)]` |
| **타이포그래피 및 그래픽** | `docx4-ttf`, `docx4-shaping`, `docx4-proof`, `docx4-image`, `docx4-metafile`, `docx4-drawing`, `docx4-chart`, `docx4-omml` | `#![forbid(unsafe_code)]` |
| **조판, 렌더링 및 PDF** | `docx4-layout`, `docx4-render`, `docx4-pdf` | `#![forbid(unsafe_code)]` |
| **엔진, 쿼리 및 도구** | `docx4-query`, `docx4-collab`, `docx4-session`, `docx4-engine`, `docx4-mcp`, `docx4-zotero`, `docx4`, `docx4-cli` | `#![forbid(unsafe_code)]` |
| **WebAssembly ABI** | `docx4-wasm` (C-ABI `32`개 내보내기) | `cfg_attr(not(wasm32), forbid(unsafe_code))` (`0` `unsafe`) |

</details>

## 개발

```bash
# 전체 로컬 빌드, 위생 감사, 테스트, 시각 게이트 및 WASM 파이프라인 일괄 실행
./scripts/build_all.sh

# 또는 개별 게이트 직접 실행:
python3 scripts/audit_genuine_loc.py --strict
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
DOCX4_FONT_DIR=assets/fonts cargo test --workspace --all-targets --locked
DOCX4_FONT_DIR=assets/fonts cargo test --workspace --doc --locked

# 150 DPI 외부 시각 패리티 래칫 (계층화 실제 코퍼스 52문서 + 문서별 기준선, Linux CI 하한)
DOCX4_FONT_DIR=assets/fonts python3 scripts/visual_parity_writer.py --cli ./target/release/docx4 --dpi 150 --workers 4 --strict-pages --baseline docs/visual-baseline.json --baseline-profile linux --max-ssim-drop 0.015 --max-w16-drop 0.5 --max-fg-drop 1.5 --max-iou-drop 0.02 --min-ssim 0.95 --min-w16 98.5 --min-fg-w16 28.0 --min-ink-iou 0.46 --min-doc-ssim 0.60 --min-doc-w16 91.0 --min-doc-fg-w16 2.2 --min-doc-ink-iou 0.07

# 외부 헤드리스 라운드트립 재오픈, 코퍼스 기능 매트릭스 및 벤치마크 회귀 게이트 (<= 2.0x)
DOCX4_FONT_DIR=assets/fonts python3 scripts/corpus_roundtrip_reopen.py --cli ./target/release/docx4 --workers 4
python3 scripts/corpus_feature_matrix.py --check
python3 scripts/check_bench_regression.py --cli ./target/release/docx4 --baseline docs/bench-baseline.json --iterations 5 --samples 5 --warmup 1 --max-ratio 2.0
```

- **구조 위생 및 공개 API 게이트.** `python3 scripts/audit_genuine_loc.py --strict`는 `Cargo.lock` 외부 의존성 0개, `#![forbid(unsafe_code)]`, 프로덕션 `.unwrap()`·`.expect()`·`todo!()` 부재, 실제 모듈 연결, 454개 코퍼스 SHA-256 일치, README 브랜드 정제를 검사합니다. `scripts/public_api_snapshot.py --check`로 31개 배포 크레이트의 공개 API(`4,708`개 항목)를 고정하며, `scripts/run_semver_checks.sh`가 `docs/api/semver-baseline.txt`의 우회 불가 `CHANGELOG.md`·`Cargo.toml` SemVer 가드를 검증합니다.
- **정적 분석, 커버리지 하한, 퍼징, 보안 스캔.** CI에서 무조건 실행되는 `cargo-llvm-cov` 커버리지 하한(`--fail-under-lines 55 --fail-under-regions 50`, SonarCloud 업로드와 독립), `cargo-deny`(`deny.toml`), 격리된 `fuzz/` libFuzzer 스모크 타깃, Trivy 취약점·시크릿·설정 스캔(`trivy.yaml`), 버전 고정 Semgrep SAST(Rust·JavaScript·시크릿·GitHub Actions, `.github/workflows/security.yml`)를 실행하며 모든 워크플로 액션은 40자리 커밋 SHA로 고정합니다.
- **릴리스.** `v*` 태그를 올리면 4개 타깃 네이티브 바이너리, 결정적 `docx4_wasm.wasm` 및 `PROVENANCE.json`, CycloneDX SBOM, `SHA256SUMS.txt`를 생성해 GitHub Release에 첨부합니다(`.github/workflows/release.yml`).

## 문서

- [docs/ARCHITECTURE_SPEC.md](docs/ARCHITECTURE_SPEC.md) — 33개 크레이트 DAG, 지원 표준 및 단계별 문서 색인
- [docs/CRATE_GRAPH.md](docs/CRATE_GRAPH.md) — 배포 크레이트 경계 및 `docx4-validate` 공개 표면 감사
- [docs/PIXEL_PARITY_REPORT.md](docs/PIXEL_PARITY_REPORT.md) — `0-LSB` 네이티브/WASM 패리티, 52문서 3계층 라운드트립 재오픈 게이트 및 플랫폼별 150 DPI 시각 래칫 보고서
- [docs/QUALITY_QUEUE.md](docs/QUALITY_QUEUE.md) — Linux vs macOS OpenType 수직 메트릭 원인 분석, Round 3 개선 수치 및 최악 문서 우선순위 큐
- [docs/visual-baseline.json](docs/visual-baseline.json) — 문서별 150 DPI SSIM, W16, FG `<=16`, Ink IoU 회귀 래칫 기준선
- [docs/CORPUS_FEATURE_MATRIX.md](docs/CORPUS_FEATURE_MATRIX.md) — 454개 매니페스트 코퍼스 기준 DOM 기반 기능 × 샘플 커버리지 매트릭스(25개 기능 전체 `>= 1`)
- [docs/bench-baseline.json](docs/bench-baseline.json) — `scripts/check_bench_regression.py`로 검증하는 벤치마크 기준선
- [fuzz/README.md](fuzz/README.md) — 격리된 `cargo-fuzz` / libFuzzer 타깃(`fuzz_docx_open_save`, `fuzz_xml_parse`, `fuzz_docbin_open`, `fuzz_layout_render`)
- [docs/policy-decisions.md](docs/policy-decisions.md) — 핵심 엔지니어링·보안·CSPRNG·CI/CD 정책 결정 기록
- [PROVENANCE.md](PROVENANCE.md) — 표준 기반 구현 출처 및 엔지니어링 확인서
- [web/README.md](web/README.md) — 로컬 WebAssembly 스튜디오 및 브라우저 SDK 안내서
- [CHANGELOG.md](CHANGELOG.md), [CONTRIBUTING.md](CONTRIBUTING.md), [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md), [SECURITY.md](SECURITY.md), [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)

## 피드백

버그나 문서 처리 예외 사례를 찾았다면 [이슈](https://github.com/AquilaXk/docx4/issues/new/choose)를 남겨 주세요. 질문, 아이디어, 연동 사례는 [Discussions](https://github.com/AquilaXk/docx4/discussions)에서 나눕니다.

## 후원

`docx4`는 무료 오픈소스입니다. 후원금은 표준 지원 범위 확장, 조판 정확도 개선, CI 유지에 쓰입니다. 후원은 [github.com/sponsors/AquilaXk](https://github.com/sponsors/AquilaXk)에서 할 수 있습니다.

### 후원자

여러분의 이름을 기다립니다. [후원하기](https://github.com/sponsors/AquilaXk)

## 보안

취약점은 [SECURITY.md](SECURITY.md)에 적힌 절차로 비공개 제보해 주십시오. 공개 이슈로 올리지 마십시오.

## 라이선스

`docx4`는 `MIT OR Apache-2.0` 듀얼 라이선스로 배포합니다([LICENSE](LICENSE) 참고).

- [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md): 동봉 폰트와 [tests/corpus/MANIFEST.sha256.tsv](tests/corpus/MANIFEST.sha256.tsv)에 SHA-256으로 고정한 허용 라이선스 블랙박스 코퍼스의 저작권·라이선스 고지입니다.
