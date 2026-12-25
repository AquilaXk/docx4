// SPDX-License-Identifier: MIT OR Apache-2.0

use crate::{JsonVal, MCP_TOOLS_19};

pub(crate) fn build_mcp_tool_json_schema(tool_name: &str) -> Option<JsonVal> {
    if !MCP_TOOLS_19.contains(&tool_name) {
        return None;
    }
    let mut schema = JsonVal::obj();
    schema.insert("type", JsonVal::Str("object".to_string()));
    let mut props = JsonVal::obj();
    let required: &[&str] = match tool_name {
        "execute" => {
            let mut c = JsonVal::obj();
            c.insert("type", JsonVal::Str("string".to_string()));
            props.insert("command", c);
            &["command"]
        }
        "open_document" | "save_document" => {
            let mut p = JsonVal::obj();
            p.insert("type", JsonVal::Str("string".to_string()));
            props.insert("path", p);
            &["path"]
        }
        "type_text" => {
            let mut t = JsonVal::obj();
            t.insert("type", JsonVal::Str("string".to_string()));
            props.insert("text", t);
            &["text"]
        }
        "insert_table" => {
            let mut r = JsonVal::obj();
            r.insert("type", JsonVal::Str("integer".to_string()));
            props.insert("rows", r.clone());
            props.insert("cols", r);
            &["rows", "cols"]
        }
        _ => &[],
    };
    schema.insert("properties", props);
    schema.insert(
        "required",
        JsonVal::Arr(
            required
                .iter()
                .map(|s| JsonVal::Str((*s).to_string()))
                .collect(),
        ),
    );
    Some(schema)
}
