// SPDX-License-Identifier: MIT OR Apache-2.0
//! Runnable example: parse a `.docx` document, inspect multi-story contents,
//! styles, numbering, and run indexed `DocumentQuery` searches.

use docx4::{Block, DocumentQuery, Docx};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Generate a rich in-memory sample document and re-open it from raw bytes
    let mut sample = Docx::create_sample()?;
    let bytes = sample.save_bytes()?;

    let mut doc = Docx::open_bytes(&bytes)?;
    doc.build_secondary_index();

    let mut paragraphs = 0usize;
    let mut tables = 0usize;
    for block in &doc.document.body.blocks {
        match block {
            Block::Paragraph(_) => paragraphs += 1,
            Block::Table(_) => tables += 1,
            Block::Sdt(_) | Block::Opaque(_) => {}
        }
    }

    let table_hits = doc.execute_query(&DocumentQuery::new().with_tables());
    let chart_hits = doc.execute_query(&DocumentQuery::new().with_charts());

    println!("docx4 parse_and_inspect:");
    println!("  archive_bytes: {}", bytes.len());
    println!("  paragraphs:    {}", paragraphs);
    println!(
        "  tables:        {} (query hits: {})",
        tables,
        table_hits.hits.len()
    );
    println!("  chart hits:    {}", chart_hits.hits.len());
    println!("  styles count:  {}", doc.styles.styles.len());
    println!(
        "  headers:       {}, footers: {}",
        doc.headers.len(),
        doc.footers.len()
    );
    println!(
        "  body preview:  {:?}",
        doc.plain_text_body().lines().next().unwrap_or("")
    );
    Ok(())
}
