#![no_main]
#![forbid(unsafe_code)]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = docx4::Docx::validate_bytes(data);
    if let Ok(mut doc) = docx4::Docx::open_reader_lenient(data) {
        let _ = doc.plain_text_body();
        if let Ok(saved) = doc.save_bytes() {
            let _ = docx4::Docx::open_reader_lenient(&saved);
        }
    }
});
