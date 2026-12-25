#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(docbin) = docx4_docbin::open_doc_bytes(data) {
        let _ = docbin.plain_text();
        if let Ok(docx_bytes) = docbin.to_docx_bytes() {
            let _ = docx4::Docx::open_reader_lenient(&docx_bytes);
        }
    }
});
