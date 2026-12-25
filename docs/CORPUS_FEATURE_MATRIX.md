# docx4 Corpus Feature x Sample Coverage Matrix

Generated from `tests/corpus/MANIFEST.sha256.tsv` (**453** SHA-256-pinned permissive fixtures).

## Corpus Suites

| Suite | Fixtures |
| :--- | ---: |
| `apache_poi_doc` | 173 |
| `docx_rs_samples` | 73 |
| `poi_word_samples` | 131 |
| `word_real_samples` | 46 |
| `wordcraft_calibration` | 30 |

## Feature Coverage Matrix

| Feature | Fixtures | Min Gate | Status | Representative Samples |
| :--- | ---: | ---: | :---: | :--- |
| `tables` | 57 | >= 40 | PASS | `wordcraft_calibration/23-tc-no-p.docx`, `word_real_samples/spec_blk-containing-table.docx`, `word_real_samples/spec_blk-paras-and-tables.docx` |
| `nested_tables` | 6 | >= 3 | PASS | `word_real_samples/spec_blk-paras-and-tables.docx`, `docx_rs_samples/fixtures__nested_table__nested_table.docx`, `poi_word_samples/60329.docx` |
| `merged_cells` | 15 | >= 10 | PASS | `word_real_samples/spec_tbl-cell-access.docx`, `word_real_samples/spec_tbl-cell-props.docx`, `docx_rs_samples/fixtures__from_doc__from_doc.docx` |
| `styles` | 257 | >= 150 | PASS | `wordcraft_calibration/00-control.docx`, `wordcraft_calibration/02-dup-entry.docx`, `wordcraft_calibration/03-case-collision.docx` |
| `numbering` | 58 | >= 40 | PASS | `word_real_samples/spec_num-having-numbering-part.docx`, `word_real_samples/spec_txt-font-props.docx`, `word_real_samples/spec_default.docx` |
| `headers` | 80 | >= 20 | PASS | `wordcraft_calibration/00-control.docx`, `wordcraft_calibration/02-dup-entry.docx`, `wordcraft_calibration/03-case-collision.docx` |
| `footers` | 42 | >= 20 | PASS | `word_real_samples/spec_blk-paras-and-tables.docx`, `word_real_samples/spec_doc-add-section.docx`, `word_real_samples/spec_doc-odd-even-hdrs.docx` |
| `footnotes` | 86 | >= 5 | PASS | `wordcraft_calibration/00-control.docx`, `wordcraft_calibration/02-dup-entry.docx`, `wordcraft_calibration/03-case-collision.docx` |
| `endnotes` | 52 | >= 3 | PASS | `word_real_samples/spec_blk-paras-and-tables.docx`, `word_real_samples/spec_doc-add-section.docx`, `word_real_samples/spec_doc-odd-even-hdrs.docx` |
| `comments` | 44 | >= 5 | PASS | `wordcraft_calibration/00-control.docx`, `wordcraft_calibration/02-dup-entry.docx`, `wordcraft_calibration/03-case-collision.docx` |
| `hyperlinks` | 18 | >= 10 | PASS | `word_real_samples/spec_par-hlink-frags.docx`, `word_real_samples/spec_par-hyperlinks.docx`, `word_real_samples/spec_par-rendered-page-breaks.docx` |
| `fields` | 26 | >= 15 | PASS | `wordcraft_calibration/22-fld-unbalanced.docx`, `docx_rs_samples/fixtures__instr_links__instr_links.docx`, `docx_rs_samples/fixtures__page_num_in_header__page_num_in_header.docx` |
| `sdts` | 20 | >= 5 | PASS | `docx_rs_samples/fixtures__page_num_in_header__page_num_in_header.docx`, `docx_rs_samples/fixtures__spec_vanish__spec_vanish.docx`, `docx_rs_samples/fixtures__toc0__toc0.docx` |
| `smarttags` | 3 | >= 1 | PASS | `poi_word_samples/drawing.docx`, `poi_word_samples/form_footnotes.docx`, `poi_word_samples/smarttag-snippet.docx` |
| `drawings` | 63 | >= 15 | PASS | `wordcraft_calibration/00-control.docx`, `wordcraft_calibration/02-dup-entry.docx`, `wordcraft_calibration/03-case-collision.docx` |
| `images` | 60 | >= 15 | PASS | `wordcraft_calibration/00-control.docx`, `wordcraft_calibration/02-dup-entry.docx`, `wordcraft_calibration/03-case-collision.docx` |
| `charts` | 3 | >= 3 | PASS | `word_real_samples/spec_shp-inline-shape-access.docx`, `poi_word_samples/61745.docx`, `poi_word_samples/chartex.docx` |
| `smartart` | 1 | >= 1 | PASS | `word_real_samples/spec_shp-inline-shape-access.docx` |
| `omml_math` | 0 | >= 0 | PASS | — |
| `tracked_changes` | 66 | >= 5 | PASS | `wordcraft_calibration/00-control.docx`, `wordcraft_calibration/02-dup-entry.docx`, `wordcraft_calibration/03-case-collision.docx` |
| `bookmarks` | 122 | >= 20 | PASS | `wordcraft_calibration/00-control.docx`, `wordcraft_calibration/02-dup-entry.docx`, `wordcraft_calibration/03-case-collision.docx` |
| `theme` | 194 | >= 100 | PASS | `wordcraft_calibration/27-dml-integer-control.docx`, `wordcraft_calibration/28-dml-fractional.docx`, `wordcraft_calibration/29-dml-fallback-fractional.docx` |
| `encrypted_ooxml` | 2 | >= 2 | PASS | `poi_word_samples/bug53475-password-is-pass.docx`, `poi_word_samples/bug53475-password-is-solrcell.docx` |
| `doc_binary_cfb` | 172 | >= 160 | PASS | `apache_poi_doc/20-Force-on-a-current-S00.doc`, `apache_poi_doc/47304.doc`, `apache_poi_doc/47950_lower.doc` |
| `malformed_or_adversarial` | 59 | >= 20 | PASS | `wordcraft_calibration/01-not-zip.docx`, `wordcraft_calibration/02-dup-entry.docx`, `wordcraft_calibration/03-case-collision.docx` |
