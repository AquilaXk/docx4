<h1 align="center">docx4</h1>

<p align="center">
  Rust와 WebAssembly로 만든 클린룸 무의존 ECMA-376 WordprocessingML(<code>.docx</code>) 및 <code>[MS-DOC]</code> CFBF 바이너리(<code>.doc</code>) 문서 엔진입니다.
</p>

<p align="center">
  <a href="https://github.com/AquilaXk/docx4/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/AquilaXk/docx4/actions/workflows/ci.yml/badge.svg?branch=main&style=flat-square"></a>
  <a href="https://github.com/AquilaXk/docx4/actions/workflows/security.yml"><img alt="Security" src="https://github.com/AquilaXk/docx4/actions/workflows/security.yml/badge.svg?branch=main&style=flat-square"></a>
  <a href="https://github.com/AquilaXk/docx4/releases"><img alt="Release" src="https://img.shields.io/github/v/release/AquilaXk/docx4?include_prereleases&style=flat-square"></a>
  <a href="https://www.npmjs.com/package/@aquilaxk/docx4-wasm"><img alt="npm" src="https://img.shields.io/npm/v/@aquilaxk/docx4-wasm?style=flat-square&logo=npm"></a>
  <a href="LICENSE"><img alt="License" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue?style=flat-square"></a>
  <a href="https://github.com/sponsors/AquilaXk"><img alt="GitHub Sponsors" src="https://img.shields.io/github/sponsors/AquilaXk?style=flat-square&logo=githubsponsors&label=Sponsors"></a>
</p>

<p align="center">
  <a href="#빠른-시작"><b>빠른 시작</b></a> ·
  <a href="#npm--webassembly-sdk"><b>npm SDK</b></a> ·
  <a href="#아키텍처"><b>아키텍처</b></a> ·
  <a href="#개발"><b>개발</b></a> ·
  <a href="README.md">English</a> | 한국어
</p>

`docx4`는 **외부 Rust 크레이트 0개**, **런타임 npm 의존성 0개**로 `.docx`와 레거시 `.doc` 문서를 파싱, 검증, 조판, 편집, 래스터화, 내보내기합니다. 워크스페이스는 **33개 크레이트**(프로덕션 코드 `238,758` LOC, 테스트 `937`건 통과, 모든 타깃 `unsafe` 블록 `0`개)로 구성하며, 네이티브 CLI와 `@aquilaxk/docx4-wasm` 브라우저·Node.js 패키지를 함께 배포합니다.

## 주요 기능

- **무의존 클린룸 Rust.** `Cargo.lock`에 외부 크레이트가 없으며, 네이티브 크레이트 32개 전체에 `#![forbid(unsafe_code)]`를 적용합니다(`docx4-wasm`은 `cfg_attr(not(target_arch = "wasm32"), forbid(unsafe_code))`이며 모든 타깃에서 `unsafe` 블록 0개). 프로덕션 코드에 `.unwrap()`·`.expect()`·`todo!()`와 `pub fn -> Result<_, String>`이 없고, 에러 타입 39개 모두 `#[non_exhaustive]`입니다.
- **실패 닫힘 OPC, SWAR XML, 암호화.** 순수 Rust RFC 1951/1950 DEFLATE/zlib(`docx4-flate`)과 OLE2/CFB(`docx4-cfb`), ZIP64 LFH/CD 일치 검사와 겹침 탐지, 스트리밍 압축비 한도, SSRF·외부 비콘 격리(`Docx::warnings()`), 8바이트 `u64` SWAR UTF-8·XML 1.0 구분자 스캐너, W3C Exc-C14N, Merkle DOM 비교·패치, 필수 `<dataIntegrity>` 검증을 포함한 `[MS-OFFCRYPTO]` Agile 4.4 / Standard 4.2 암호화, SARIF 2.1.0 출력과 국소 자동 복구를 갖춘 ECMA-376 적합성 검증을 제공합니다.
- **레거시 `[MS-DOC]` 바이너리 엔진과 양방향 포맷 변환.** `nFib >= 0x00C1`(97–2003) 및 구버전 `nFib < 0x00C1`(6.0/95) FIB, CLX/피스 테이블(`Prm0`/`Prm1`), FKP `PAPX`/`CHPX`/`SEPX`/`TAPX`, SPRM, `STSH`, `PlfLst`/`PlfLfo`, Escher/OfficeArt, Binary RC4 / CryptoAPI RC4 복호화, `.doc` 변환을 구현했습니다. SHA-256으로 고정한 **453개 코퍼스**(`280`개 `.docx` + `173`개 `.doc`)에서 패닉 0건, `.doc` 173건 전체 명시 분류(`162`건 정상 변환 + `3`건 암호화 + `8`건 손상·95 이전 문서 실패 닫힘 거부)를 검증했습니다. Flat OPC XML, WordML 2003, RTF, HTML5/CSS, GFM Markdown, ODT, JSON AST, 일반 텍스트 양방향 변환도 지원합니다.
- **조판, 셰이핑, 교정, 증분 레이아웃.** 22개 레이아웃 하위 시스템을 `layout_document` / `layout_document_incremental`에 연결했습니다. UAX #14 줄바꿈, CJK 금칙 처리, UAX #9 BiDi, 아랍어·시리아어·응코어 연결과 카시다, 인딕·동남아·한글 셰이핑, UAX #50 세로쓰기 `tbRl`, 루비, Liang 하이픈 트라이, Knuth-Plass 줄바꿈, 첫 글자 장식, 균형 다단, 각주·미주, `w:trHeight`/`tblHeader`/`cantSplit`/`vMerge` 표 분할, 부동 개체 둘러싸기 다각형, 64비트 스타일 상속 마스크, 접두·접미 COW 증분 재배치(200문단 기준 말단 재배치 중앙값 `2.46 us`)를 지원합니다. `docx4-proof`에는 Hunspell 형태소 분석, BK-트리 + QWERTY 후보 정렬, 한글 자모·받침 음운·조사·띄어쓰기 검사, 영어 문법 규칙이 들어 있습니다.
- **DrawingML, ChartML/ChartEx, OMML, 4x AA 래스터화, PDF 1.7.** 17연산 ECMA-376 가이드 수식 VM, 프리셋 도형 평가기, Hanan 격자 A\* 직교 커넥터 경로 탐색, SmartArt 레이아웃 솔버 9종, ChartML/ChartEx 통계 추세선과 축, OpenType `MATH` 상수 기반 TeX 방식 OMML 수식, 순수 Rust 4x AA 타일 풀 래스터라이저(1T/4T/8T 풀 간 `0-LSB` 결정성, Morton 글리프 아틀라스, `COLR`/`CPAL`, EMF/EMF+/WMF/PICT), TrueType/CFF 서브셋·`/ToUnicode`·ICC v2.1 sRGB `/OutputIntents`·AcroForm·PDF/UA-1 및 PDF/A-2b 검증을 포함한 PDF 1.7 내보내기를 제공합니다.
- **WebAssembly 엔진과 브라우저 SDK (`@aquilaxk/docx4-wasm`).** 결정적 `wasm32-unknown-unknown` `cdylib`(C-ABI 31개 내보내기, `--remap-path-prefix`로 호스트 경로 0개), Canvas2D·WebGPU 렌더러, React·Vue·Custom Element 어댑터, 출처 검증(`isUsableParentOrigin`)을 거치는 MessagePort 호스트 셸 임베드 RPC, `host-fonts-v1`, 실패 닫힘 `PROVENANCE.json`, 네이티브 CLI 렌더 대비 **100% `0-LSB` 픽셀 일치**를 제공합니다.
- **비용 기반 쿼리 최적화기와 명령 엔진.** `DocQueryOptimizer`가 비용 모델에 따라 `LinearScan`, `Bloom256FilterScan`, `InvertedIndexPushdown`(Okapi BM25), `IntervalTreeRangeLookup`, `SpatialGridLookup`, `CachedStyleLookup` 중 최적 경로를 고르고 `explain_plan()` 진단을 반환합니다. `docx4-engine`은 등록된 명령 `688/688`건을 모두 처리하며(`UnsupportedCommand` 0건), 빌더 API, 트랜잭션 `EditSession`, Myers LCS 비교·3-way 병합, WCAG 2.1 AA / PDF/UA-1 접근성 검사, `render_template`을 제공합니다.

## 빠른 시작

네이티브 워크스페이스와 CLI 빌드에는 Rust 1.88 이상(MSRV)이, `@aquilaxk/docx4-wasm` 패키지와 브라우저 스튜디오 실행에는 Node.js 24 이상이 필요합니다.

### Rust CLI

```bash
git clone https://github.com/AquilaXk/docx4.git
cd docx4
cargo build --release --locked -p docx4-cli --bin docx4
```

CLI 플래그(`--dpi`, `--password`, `--json`, `--threads`, `--selector`)는 인자 위치에 관계없이 동작합니다.

```bash
./target/release/docx4 validate      document.docx --strict --sarif
./target/release/docx4 inspect       document.docx --json
./target/release/docx4 render        document.docx out/pages --dpi 150 --threads 4
./target/release/docx4 pdf           document.docx out/document.pdf
./target/release/docx4 diff          before.docx after.docx --json
./target/release/docx4 convert-doc   legacy.doc converted.docx
./target/release/docx4 explain-query document.docx --selector 'p:contains("Clause")' --json
./target/release/docx4 bench         document.docx --iterations 5 --dpi 150
```

### npm 패키지와 브라우저 스튜디오

```bash
npm install @aquilaxk/docx4-wasm
```

저장소에서 COOP/COEP와 엄격한 CSP 헤더가 적용된 로컬 브라우저 스튜디오를 바로 띄울 수 있습니다.

```bash
npm run dev   # web/dev-server.mjs 실행
```

## npm & WebAssembly SDK

`@aquilaxk/docx4-wasm`은 무의존 ESM 모듈, TypeScript 타입 선언, 컴파일된 `docx4_wasm.wasm`을 담고 있습니다. `./bridge`, `./canvas2d`, `./webgpu`, `./embed/protocol`, `./embed/host-fonts`, `./adapters/react`, `./adapters/vue`, `./adapters/custom-element`, `./wasm`, `./provenance` 서브패스를 제공합니다. 자세한 사용법은 [web/README.md](web/README.md)에 있습니다.

```ts
import { Canvas2dPageRenderer, Docx4WasmBridge } from "@aquilaxk/docx4-wasm";

const bridge = await Docx4WasmBridge.load();
const session = bridge.createBlank();

session.appendParagraph("분기 기술 보고서", "Heading1");
session.appendParagraph("WebAssembly 환경에서 결정적 레이아웃과 렌더링을 실행합니다.");

const frame = session.renderPageRgba(0, 150);
const renderer = new Canvas2dPageRenderer(canvas);
renderer.present(frame, session.getState().caret);

const pdfBytes = session.exportPdf();
const docxBytes = session.exportDocx();

renderer.dispose();
session.close();
```

## 아키텍처

33개 순수 Rust 크레이트가 순환 없는 단방향 DAG를 이룹니다. 컨테이너·암호화 계층(`docx4-flate`, `docx4-cfb`, `docx4-opc`, `docx4-xml`, `docx4-crypto`) 위에 문서 모델과 변환 계층(`docx4-model`, `docx4-docbin`, `docx4-formats`, `docx4-validate`)이 올라가고, 그 위에서 조판·그래픽·렌더링 계층(`docx4-units`, `docx4-ttf`, `docx4-shaping`, `docx4-style`, `docx4-numbering`, `docx4-fields`, `docx4-proof`, `docx4-drawing`, `docx4-chart`, `docx4-omml`, `docx4-metafile`, `docx4-image`, `docx4-layout`, `docx4-render`, `docx4-pdf`)이 동작하며, 마지막으로 엔진·쿼리·세션·협업·CLI·MCP·WebAssembly 인터페이스로 노출합니다.

<details>
<summary>저장소 구조</summary>

```
docx4/
├── crates/
│   ├── docx4/                  # 고수준 Rust SDK, 빌더, 비교·병합, 코퍼스 러너, 예제
│   ├── docx4-cli/              # 플래그 위치 무관 CLI (validate, inspect, render, pdf, diff, convert-doc)
│   ├── docx4-wasm/             # wasm32-unknown-unknown cdylib (C-ABI 31개 내보내기, unsafe 0개)
│   ├── docx4-flate/, docx4-cfb/, docx4-opc/, docx4-xml/, docx4-crypto/, docx4-validate/
│   ├── docx4-model/, docx4-docbin/, docx4-formats/, docx4-units/, docx4-style/, docx4-numbering/
│   ├── docx4-ttf/, docx4-shaping/, docx4-fields/, docx4-proof/, docx4-layout/
│   ├── docx4-drawing/, docx4-chart/, docx4-omml/, docx4-metafile/, docx4-image/
│   ├── docx4-render/, docx4-pdf/
│   └── docx4-query/, docx4-engine/, docx4-session/, docx4-collab/, docx4-mcp/, docx4-zotero/
├── web/                        # @aquilaxk/docx4-wasm 패키지 (src/, embed/, dist/, tests/, PROVENANCE.json)
├── assets/fonts/               # 결정적 테스트용 허용 라이선스 메트릭 호환 폰트
├── tests/corpus/               # SHA-256 고정 453개 허용 라이선스 코퍼스 (MANIFEST.sha256.tsv)
├── scripts/                    # 클린룸 LOC 감사 및 외부 시각 패리티 하네스
├── docs/                       # 아키텍처 문서 및 단계별 벤치마크 보고서
└── .github/workflows/          # CI, 보안(Trivy/Semgrep), 회귀, 릴리스(OIDC npm 배포)
```

</details>

<details>
<summary>워크스페이스 크레이트 및 검증 지표 (33개 크레이트, <code>.rs</code> 568개, 프로덕션 238,758 LOC, 테스트 937건)</summary>

| Crate | Rust Files | Prod Code LOC | Test Code LOC | `#[test]` | Unsafe Policy |
| :--- | ---: | ---: | ---: | ---: | :--- |
| `docx4` | 11 | 2,622 | 2,634 | 31 | `#![forbid(unsafe_code)]` |
| `docx4-cfb` | 2 | 920 | 236 | 11 | `#![forbid(unsafe_code)]` |
| `docx4-chart` | 8 | 7,295 | 950 | 25 | `#![forbid(unsafe_code)]` |
| `docx4-cli` | 2 | 763 | 296 | 2 | `#![forbid(unsafe_code)]` |
| `docx4-collab` | 7 | 5,453 | 935 | 21 | `#![forbid(unsafe_code)]` |
| `docx4-crypto` | 12 | 4,017 | 710 | 20 | `#![forbid(unsafe_code)]` |
| `docx4-docbin` | 22 | 10,402 | 1,148 | 34 | `#![forbid(unsafe_code)]` |
| `docx4-drawing` | 9 | 7,086 | 748 | 19 | `#![forbid(unsafe_code)]` |
| `docx4-engine` | 39 | 15,897 | 2,336 | 42 | `#![forbid(unsafe_code)]` |
| `docx4-fields` | 8 | 3,734 | 505 | 16 | `#![forbid(unsafe_code)]` |
| `docx4-flate` | 3 | 730 | 243 | 19 | `#![forbid(unsafe_code)]` |
| `docx4-formats` | 23 | 12,350 | 1,200 | 39 | `#![forbid(unsafe_code)]` |
| `docx4-image` | 18 | 8,021 | 957 | 27 | `#![forbid(unsafe_code)]` |
| `docx4-layout` | 49 | 15,981 | 2,425 | 48 | `#![forbid(unsafe_code)]` |
| `docx4-mcp` | 6 | 1,372 | 194 | 5 | `#![forbid(unsafe_code)]` |
| `docx4-metafile` | 20 | 9,865 | 1,781 | 40 | `#![forbid(unsafe_code)]` |
| `docx4-model` | 11 | 6,050 | 1,923 | 21 | `#![forbid(unsafe_code)]` |
| `docx4-numbering` | 6 | 2,080 | 490 | 16 | `#![forbid(unsafe_code)]` |
| `docx4-omml` | 16 | 8,816 | 1,238 | 21 | `#![forbid(unsafe_code)]` |
| `docx4-opc` | 23 | 6,247 | 2,798 | 47 | `#![forbid(unsafe_code)]` |
| `docx4-pdf` | 28 | 10,938 | 2,112 | 40 | `#![forbid(unsafe_code)]` |
| `docx4-proof` | 20 | 8,482 | 1,017 | 44 | `#![forbid(unsafe_code)]` |
| `docx4-query` | 8 | 4,703 | 705 | 23 | `#![forbid(unsafe_code)]` |
| `docx4-render` | 11 | 4,970 | 1,174 | 24 | `#![forbid(unsafe_code)]` |
| `docx4-session` | 5 | 4,389 | 827 | 22 | `#![forbid(unsafe_code)]` |
| `docx4-shaping` | 20 | 9,173 | 974 | 55 | `#![forbid(unsafe_code)]` |
| `docx4-style` | 7 | 4,618 | 963 | 19 | `#![forbid(unsafe_code)]` |
| `docx4-ttf` | 21 | 12,607 | 1,432 | 22 | `#![forbid(unsafe_code)]` |
| `docx4-units` | 17 | 5,661 | 1,824 | 46 | `#![forbid(unsafe_code)]` |
| `docx4-validate` | 106 | 36,251 | 3,030 | 84 | `#![forbid(unsafe_code)]` |
| `docx4-wasm` | 1 | 1,038 | 187 | 4 | `cfg_attr(not(wasm32), forbid(unsafe_code))` (`0` `unsafe`) |
| `docx4-xml` | 19 | 5,566 | 1,668 | 46 | `#![forbid(unsafe_code)]` |
| `docx4-zotero` | 4 | 661 | 168 | 4 | `#![forbid(unsafe_code)]` |
| **합계 (33개 크레이트)** | **562** | **238,758** | **39,828** | **937** | **32 forbid + 1 cfg_attr wasm32 (0 unsafe)** |

여기에 `crates/docx4/examples/` 6개 파일 `2,600` LOC가 더해져 전체 비공백·비주석 Rust 코드는 `281,186` LOC입니다(`audit_genuine_loc.py` 기준 알고리즘 `230,028` + 명세 테이블 `9,112`, 테스트/프로덕션 비율 `16.68%`, `src/` 최대 파일 `1,994 <= 2,000` LOC).

</details>

<details>
<summary>헤드리스 참조 렌더러 대비 외부 시각 패리티 (150 DPI, 19개 문서 / 29페이지)</summary>

[`scripts/visual_parity_writer.py`](scripts/visual_parity_writer.py)로 헤드리스 참조 렌더러 + `pdftoppm -r 150` 결과와 직접 비교하고 CI 게이트(`--strict-pages --min-ssim 0.90 --min-w16 96.0 --min-fg-w16 17.0`)로 검증합니다.

| Document (150 DPI) | Page | Pages (`docx4` / Ref) | Whole Exact | Whole `<=16` | Whole MAE | Whole SSIM | FG Exact | FG `<=16` | FG `+/-1px` | Ink IoU |
| :--- | :---: | :---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `docx4_phase5_reference.docx` | P1–P2 | **2 vs 2** | 90.43%–92.09% | 92.20%–92.82% | 7.55–9.78 | 0.7614–0.7679 | 20.86%–46.27% | 35.74%–50.12% | 37.17%–54.66% | 0.2867–0.5553 |
| `docx4_phase2_showcase.docx` | P1–P2 | **2 vs 2** | 88.19%–94.78% | 90.23%–95.80% | 6.11–11.07 | 0.7279–0.8511 | 6.78%–11.30% | 9.07%–21.64% | 12.15%–24.29% | 0.1391–0.2140 |
| `61745.docx` | P1 | **1 vs 1** | 91.89% | 92.26% | 7.16 | 0.7969 | 50.08% | 51.62% | 57.21% | 0.5863 |
| `chartex.docx` | P1–P3 | **3 vs 3** | 89.07%–94.70% | 89.73%–95.80% | 3.32–9.14 | 0.7538–0.8497 | 1.96%–9.66% | 4.33%–40.22% | 5.40%–44.42% | 0.1629–0.5116 |
| `DiffFirstPageHeadFoot.docx` | P1–P2 | **2 vs 2** | 98.84%–99.18% | 98.97%–99.24% | 1.22–1.56 | 0.9673–0.9717 | 2.12%–6.83% | 5.84%–13.31% | 13.71%–28.14% | 0.1514–0.2906 |
| `spec_shp-inline-shape-access.docx` | P1 | **1 vs 1** | 94.55% | 96.21% | 2.94 | 0.9307 | 2.69% | 19.56% | 24.30% | 0.4402 |
| `unit_having-images.docx` | P1 | **1 vs 1** | 93.79% | 96.29% | 2.38 | 0.9492 | 1.86% | 33.63% | 43.34% | 0.7641 |
| `spec_tbl-props.docx` | P1–P2 | **2 vs 2** | 99.52%–99.72% | 99.53%–99.72% | 0.71–1.07 | 0.9595–0.9731 | 25.12%–26.11% | 25.20%–27.32% | 42.61%–42.78% | 0.2515–0.2957 |
| `fixtures__insert_table__insert_table.docx` | P1 | **1 vs 1** | 99.64% | 99.66% | 0.78 | 0.9615 | 4.52% | 6.79% | 7.24% | 0.1356 |
| `FancyFoot.docx` | P1–P2 | **2 vs 2** | 98.67%–98.95% | 98.79%–99.00% | 1.71–2.04 | 0.9560–0.9631 | 1.04%–5.73% | 3.00%–11.37% | 7.51%–17.02% | 0.0775–0.1810 |
| `Headers.docx` | P1–P3 | **3 vs 3** | 99.96% | 99.96% | 0.06 | 0.9987–0.9989 | 3.56%–4.28% | 10.20%–10.64% | 21.41%–22.80% | 0.2332–0.2403 |
| `ComplexNumberedLists.docx` | P1 | **1 vs 1** | 98.93% | 99.05% | 1.44 | 0.9640 | 5.94% | 12.80% | 27.18% | 0.3020 |
| `fixtures__table_border__table_border.docx` | P1 | **1 vs 1** | 99.91% | 99.91% | 0.22 | 0.9860 | 31.39% | 31.39% | 31.67% | 0.3138 |
| `fixtures__nested_table__nested_table.docx` | P1 | **1 vs 1** | 99.65% | 99.66% | 0.85 | 0.9581 | 11.54% | 12.01% | 18.20% | 0.1256 |
| `Lists.doc` | P1–P2 | **2 vs 2** | 97.61%–99.35% | 97.82%–99.40% | 1.02–3.70 | 0.9015–0.9753 | 0.24%–2.62% | 2.94%–6.88% | 5.79%–8.58% | 0.0476–0.0734 |
| `47304.doc` | P1 | **1 vs 1** | 99.96% | 99.97% | 0.03 | 0.9994 | 9.51% | 27.41% | 46.21% | 0.6546 |
| `52420.doc` | P1 | **1 vs 1** | 94.09% | 94.65% | 10.00 | 0.6810 | 2.58% | 5.59% | 12.12% | 0.0995 |
| `56880.doc` | P1 | **1 vs 1** | 99.90% | 99.92% | 0.11 | 0.9989 | 27.42% | 35.57% | 54.33% | 0.6483 |
| `Bug44603.doc` | P1 | **1 vs 1** | 99.48% | 99.55% | 0.95 | 0.9635 | 0.18% | 1.96% | 4.42% | 0.0654 |
| **합계 (19개 문서, 29페이지)** | **29 pp** | **19 / 19 (100%)** | **96.65%** | **97.26%** | — | **0.9107** | **11.52%** | **18.64%** | **26.01%** | **0.2849** |

</details>

## 개발

```bash
# Rust 워크스페이스 전체 테스트 (33개 크레이트, 937건, 453개 코퍼스 포함)
DOCX4_FONT_DIR=assets/fonts RUSTFLAGS="-D warnings" cargo test --locked --workspace --no-fail-fast

# 포맷, 엄격 Clippy, rustdoc, 벤치마크
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo bench --workspace --locked

# 클린룸 LOC, 무의존성, unsafe 부재, 코퍼스 SHA-256 감사
python3 scripts/audit_genuine_loc.py --strict

# WebAssembly 빌드 + npm SDK 검증 (0-LSB 패리티, 출처 무결성, 패키징, CSP 개발 서버)
RUSTFLAGS="--remap-path-prefix=$PWD=/workspace" cargo build --release --locked -p docx4-wasm --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/docx4_wasm.wasm web/docx4_wasm.wasm
npm run build && npm run verify:provenance && npm test && npm run pack:check && node web/dev-server.mjs --check

# 150 DPI 외부 시각 패리티 게이트
DOCX4_FONT_DIR=assets/fonts python3 scripts/visual_parity_writer.py --cli ./target/release/docx4 --dpi 150 --strict-pages --min-ssim 0.90 --min-w16 96.0 --min-fg-w16 17.0
```

- **클린룸 감사.** `python3 scripts/audit_genuine_loc.py --strict`는 `Cargo.lock` 외부 의존성 0개, `#![forbid(unsafe_code)]`, 프로덕션 `.unwrap()`·`.expect()`·`todo!()` 부재, 실제 모듈 연결, 453개 코퍼스 SHA-256 일치, README 브랜드 정제를 검사합니다. 자세한 기준은 [CLEANROOM_PROVENANCE.md](CLEANROOM_PROVENANCE.md)에 있습니다.
- **정적 분석과 보안 스캔.** CI에서 SonarCloud 커버리지·품질 게이트(`sonar-project.properties`), Trivy 취약점·시크릿·설정 스캔(`trivy.yaml`), 버전 고정 Semgrep SAST(Rust·JavaScript·시크릿·GitHub Actions, `.github/workflows/security.yml`)를 실행합니다.
- **릴리스와 npm 배포.** `v*` 태그를 올리면 4개 타깃 네이티브 바이너리, CycloneDX SBOM, `SHA256SUMS.txt`를 생성하고 npm OIDC Trusted Publishing과 Sigstore provenance로 `@aquilaxk/docx4-wasm`을 배포합니다(`.github/workflows/release.yml`).
- **기여와 변경 이력.** [CONTRIBUTING.md](CONTRIBUTING.md), [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md), [CHANGELOG.md](CHANGELOG.md)를 참고하십시오.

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
