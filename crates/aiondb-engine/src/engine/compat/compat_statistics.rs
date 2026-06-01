pub(super) fn split_statistics_key_items(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut in_string = false;
    let mut item_start = 0usize;
    let bytes = raw.as_bytes();
    let mut idx = 0usize;
    while idx < bytes.len() {
        let b = bytes[idx];
        if in_string {
            if b == b'\'' {
                if idx + 1 < bytes.len() && bytes[idx + 1] == b'\'' {
                    idx += 2;
                    continue;
                }
                in_string = false;
            }
            idx += 1;
            continue;
        }
        match b {
            b'\'' => in_string = true,
            b'(' => depth += 1,
            b')' => {
                if depth > 0 {
                    depth -= 1;
                }
            }
            b',' if depth == 0 => {
                if let Some(segment) = raw.get(item_start..idx) {
                    let trimmed = segment.trim();
                    if !trimmed.is_empty() {
                        out.push(trimmed.to_owned());
                    }
                }
                item_start = idx + 1;
            }
            _ => {}
        }
        idx += 1;
    }
    if let Some(segment) = raw.get(item_start..) {
        let trimmed = segment.trim();
        if !trimmed.is_empty() {
            out.push(trimmed.to_owned());
        }
    }
    out
}

pub(super) fn statistics_key_is_expression(item: &str) -> bool {
    let trimmed = item.trim();
    trimmed.starts_with('(') && trimmed.ends_with(')')
}
