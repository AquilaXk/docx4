// SPDX-License-Identifier: MIT OR Apache-2.0

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CslCiteItem {
    pub id: String,
    pub author_family: String,
    pub year: String,
    pub locator_kind: Option<String>,
    pub locator_val: Option<String>,
}

pub(crate) fn format_csl_locator(kind: &str, val: &str) -> String {
    let prefix = match kind.trim().to_ascii_lowercase().as_str() {
        "page" | "p" => {
            if val.contains('-') || val.contains(',') {
                "pp."
            } else {
                "p."
            }
        }
        "chapter" | "chap" => "ch.",
        "section" | "sec" => "sec.",
        "figure" | "fig" => "fig.",
        "volume" | "vol" => "vol.",
        _ => "p.",
    };
    format!("{} {}", prefix, val.trim())
}

pub(crate) fn format_csl_citation_cluster(style: &str, items: &[CslCiteItem]) -> String {
    if items.is_empty() {
        return String::new();
    }
    if style.eq_ignore_ascii_case("ieee") {
        let nums: Vec<String> = (1..=items.len()).map(|i| format!("{}", i)).collect();
        return format!("[{}]", nums.join(", "));
    }
    let parts: Vec<String> = items
        .iter()
        .map(|it| {
            let mut s = format!("{}, {}", it.author_family, it.year);
            if let (Some(k), Some(v)) = (&it.locator_kind, &it.locator_val) {
                s.push_str(", ");
                s.push_str(&format_csl_locator(k, v));
            }
            s
        })
        .collect();
    format!("({})", parts.join("; "))
}
