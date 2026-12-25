# docx4 Coverage-Guided Fuzzing (`cargo-fuzz` / libFuzzer)

This directory is intentionally excluded from the root Cargo workspace (`exclude = ["fuzz"]`) so the root `Cargo.lock` maintains **0 external crates**.

## Targets

- `fuzz_docx_open_save`: OPC + WordprocessingML open, validation, text extraction, and strict save roundtrip.
- `fuzz_xml_parse`: SWAR XML 1.0 parser and canonical serializer roundtrip under fail-closed `XmlLimits`.
- `fuzz_docbin_open`: Legacy `[MS-DOC]` CFBF binary parser and `.doc -> .docx` lowering pipeline.
- `fuzz_layout_render`: End-to-end open, pagination layout, and 72-DPI pixel rasterization.

## Running Locally

```bash
rustup toolchain install nightly
cargo install cargo-fuzz
cargo +nightly fuzz run fuzz_docx_open_save -- -max_total_time=60
```
