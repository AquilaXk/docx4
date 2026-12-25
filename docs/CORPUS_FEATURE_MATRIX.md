# docx4 Corpus Feature x Sample Coverage Matrix

Generated from `tests/corpus/MANIFEST.sha256.tsv` (**454** SHA-256-pinned permissive fixtures).

## Corpus Suites

| Suite | Fixtures |
| :--- | ---: |
| `apache_poi_doc` | 173 |
| `docx4_cleanroom` | 1 |
| `docx_rs_samples` | 73 |
| `poi_word_samples` | 131 |
| `word_real_samples` | 46 |
| `wordcraft_calibration` | 30 |

## Feature Coverage Matrix

| Feature | Fixtures | Min Gate | Status | Representative Samples |
| :--- | ---: | ---: | :---: | :--- |
| `tables` | 54 | >= 40 | PASS | `word_real_samples/spec_blk-containing-table.docx`, `word_real_samples/spec_blk-paras-and-tables.docx`, `word_real_samples/spec_sct-inner-content.docx` |
| `nested_tables` | 5 | >= 3 | PASS | `word_real_samples/spec_blk-paras-and-tables.docx`, `docx_rs_samples/fixtures__nested_table__nested_table.docx`, `poi_word_samples/60329.docx` |
| `merged_cells` | 14 | >= 10 | PASS | `word_real_samples/spec_tbl-cell-access.docx`, `word_real_samples/spec_tbl-cell-props.docx`, `docx_rs_samples/fixtures__from_doc__from_doc.docx` |
| `styles` | 227 | >= 150 | PASS | `wordcraft_calibration/00-control.docx`, `wordcraft_calibration/27-dml-integer-control.docx`, `word_real_samples/spec_blk-containing-table.docx` |
| `numbering` | 57 | >= 40 | PASS | `word_real_samples/spec_num-having-numbering-part.docx`, `word_real_samples/spec_txt-font-props.docx`, `word_real_samples/spec_default.docx` |
| `headers` | 32 | >= 20 | PASS | `wordcraft_calibration/00-control.docx`, `word_real_samples/spec_blk-paras-and-tables.docx`, `word_real_samples/spec_doc-add-section.docx` |
| `footers` | 26 | >= 20 | PASS | `word_real_samples/spec_blk-paras-and-tables.docx`, `word_real_samples/spec_doc-add-section.docx`, `word_real_samples/spec_hdr-header-footer.docx` |
| `footnotes` | 6 | >= 5 | PASS | `wordcraft_calibration/00-control.docx`, `docx_rs_samples/fixtures__footnotes__footnotes.docx`, `poi_word_samples/Bug54849.docx` |
| `endnotes` | 2 | >= 2 | PASS | `poi_word_samples/Bug54849.docx`, `poi_word_samples/endnotes.docx` |
| `comments` | 11 | >= 5 | PASS | `wordcraft_calibration/00-control.docx`, `word_real_samples/spec_comments-rich-para.docx`, `docx_rs_samples/fixtures__comment__comment.docx` |
| `hyperlinks` | 17 | >= 10 | PASS | `word_real_samples/spec_par-hlink-frags.docx`, `word_real_samples/spec_par-hyperlinks.docx`, `word_real_samples/spec_par-rendered-page-breaks.docx` |
| `fields` | 25 | >= 15 | PASS | `docx_rs_samples/fixtures__instr_links__instr_links.docx`, `docx_rs_samples/fixtures__page_num_in_header__page_num_in_header.docx`, `docx_rs_samples/fixtures__spec_vanish__spec_vanish.docx` |
| `sdts` | 19 | >= 10 | PASS | `docx_rs_samples/fixtures__page_num_in_header__page_num_in_header.docx`, `docx_rs_samples/fixtures__spec_vanish__spec_vanish.docx`, `docx_rs_samples/fixtures__toc0__toc0.docx` |
| `smarttags` | 3 | >= 1 | PASS | `poi_word_samples/drawing.docx`, `poi_word_samples/form_footnotes.docx`, `poi_word_samples/smarttag-snippet.docx` |
| `drawings` | 34 | >= 20 | PASS | `wordcraft_calibration/00-control.docx`, `wordcraft_calibration/27-dml-integer-control.docx`, `word_real_samples/spec_shp-inline-shape-access.docx` |
| `images` | 34 | >= 20 | PASS | `wordcraft_calibration/00-control.docx`, `word_real_samples/spec_comments-rich-para.docx`, `word_real_samples/spec_shp-inline-shape-access.docx` |
| `charts` | 3 | >= 3 | PASS | `word_real_samples/spec_shp-inline-shape-access.docx`, `poi_word_samples/61745.docx`, `poi_word_samples/chartex.docx` |
| `smartart` | 1 | >= 1 | PASS | `word_real_samples/spec_shp-inline-shape-access.docx` |
| `omml_math` | 1 | >= 1 | PASS | `docx4_cleanroom/omml_equations.docx` |
| `tracked_changes` | 14 | >= 10 | PASS | `wordcraft_calibration/00-control.docx`, `docx_rs_samples/fixtures__comment_in_delete_in_insert__comment_in_delete_in_insert.docx`, `docx_rs_samples/fixtures__del_in_ins__del_in_ins.docx` |
| `bookmarks` | 26 | >= 15 | PASS | `wordcraft_calibration/00-control.docx`, `word_real_samples/spec_par-hlink-frags.docx`, `docx_rs_samples/fixtures__bookmark__bookmark.docx` |
| `theme` | 189 | >= 100 | PASS | `wordcraft_calibration/27-dml-integer-control.docx`, `word_real_samples/spec_blk-containing-table.docx`, `word_real_samples/spec_blk-paras-and-tables.docx` |
| `encrypted_ooxml` | 2 | >= 2 | PASS | `poi_word_samples/bug53475-password-is-pass.docx`, `poi_word_samples/bug53475-password-is-solrcell.docx` |
| `doc_binary_cfb` | 159 | >= 155 | PASS | `apache_poi_doc/20-Force-on-a-current-S00.doc`, `apache_poi_doc/47304.doc`, `apache_poi_doc/47950_lower.doc` |
| `malformed_or_adversarial` | 60 | >= 20 | PASS | `wordcraft_calibration/01-not-zip.docx`, `wordcraft_calibration/02-dup-entry.docx`, `wordcraft_calibration/03-case-collision.docx` |
