use regex::Regex;
use serde::de::DeserializeOwned;
use std::sync::OnceLock;

/// Defensive LLM JSON Parser:
/// - Strips `<think>...</think>` reasoning blocks
/// - Strips markdown code fences (```json ... ```)
/// - Extracts balanced `{...}` or `[...]` from surrounding prose
/// - Handles bare objects vs single-element arrays deterministically
pub fn parse_llm_json<T: DeserializeOwned>(raw: &str) -> Result<T, String> {
    let cleaned = strip_think_and_fences(raw);

    // 1. Direct parse
    if let Ok(v) = serde_json::from_str::<T>(&cleaned) {
        return Ok(v);
    }

    // 2. Extract first balanced JSON object or array
    if let Some(extracted) = extract_balanced_json(&cleaned) {
        if let Ok(v) = serde_json::from_str::<T>(&extracted) {
            return Ok(v);
        }
        // 3. Handle bare single-element array wrapping an object or vice versa
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&extracted) {
            if let Some(arr) = val.as_array() {
                if arr.len() == 1 {
                    if let Ok(v) = serde_json::from_value::<T>(arr[0].clone()) {
                        return Ok(v);
                    }
                }
            } else if val.is_object() {
                let wrapped = serde_json::Value::Array(vec![val]);
                if let Ok(v) = serde_json::from_value::<T>(wrapped) {
                    return Ok(v);
                }
            }
        }
    }

    Err(format!(
        "Failed to parse JSON from LLM output (len={}): {}",
        raw.len(),
        cleaned.chars().take(180).collect::<String>()
    ))
}

pub fn strip_think_and_fences(raw: &str) -> String {
    static THINK_RE: OnceLock<Regex> = OnceLock::new();
    static FENCE_RE: OnceLock<Regex> = OnceLock::new();

    let think_re = THINK_RE.get_or_init(|| Regex::new(r"(?s)<think>.*?</think>").unwrap());
    let fence_re = FENCE_RE
        .get_or_init(|| Regex::new(r"(?s)```(?:json|JSON|toml|markdown|md)?\s*\n(.*?)\n```").unwrap());

    let no_think = think_re.replace_all(raw, "");
    let trimmed = no_think.trim();

    if let Some(cap) = fence_re.captures(trimmed) {
        return cap[1].trim().to_string();
    }
    trimmed.to_string()
}

pub fn extract_balanced_json(text: &str) -> Option<String> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    for (start_idx, &(byte_start, open_ch)) in chars.iter().enumerate() {
        if open_ch != '{' && open_ch != '[' {
            continue;
        }
        let close_ch = if open_ch == '{' { '}' } else { ']' };
        let mut depth = 0i32;
        let mut in_string = false;
        let mut escaped = false;

        for &(byte_pos, ch) in &chars[start_idx..] {
            if in_string {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == '"' {
                    in_string = false;
                }
                continue;
            }
            match ch {
                '"' => in_string = true,
                c if c == open_ch => depth += 1,
                c if c == close_ch => {
                    depth -= 1;
                    if depth == 0 {
                        let end = byte_pos + ch.len_utf8();
                        return Some(text[byte_start..end].to_string());
                    }
                }
                _ => {}
            }
        }
    }
    None
}
