use super::*;

/// Extract the SELECT query of a `CREATE MATERIALIZED VIEW ... AS <query>`
/// statement. Returns `None` when the SQL is not a matview CREATE (so the
/// caller can skip without spurious registry writes).
pub(in crate::engine) fn extract_matview_source(statement_sql: &str) -> Option<String> {
    let sql = trim_compat_statement(statement_sql);
    let mut cursor = 0usize;
    consume_word_ci(sql, &mut cursor, "create")?;
    consume_word_ci(sql, &mut cursor, "materialized")?;
    consume_word_ci(sql, &mut cursor, "view")?;
    let _ = consume_if_not_exists(sql, &mut cursor);
    let _ = parse_identifier_part(sql, &mut cursor);
    // Skip optional column aliases.
    if consume_punctuation(sql, &mut cursor, '(') {
        let mut depth = 1i32;
        while cursor < sql.len() && depth > 0 {
            let ch = sql[cursor..].chars().next()?;
            cursor += ch.len_utf8();
            if ch == '(' {
                depth += 1;
            } else if ch == ')' {
                depth -= 1;
            }
        }
    }
    // Skip optional USING <am>, WITH (...), TABLESPACE <name>.
    if consume_word_ci(sql, &mut cursor, "using").is_some() {
        let _ = parse_identifier_part(sql, &mut cursor);
    }
    if consume_word_ci(sql, &mut cursor, "with").is_some()
        && consume_punctuation(sql, &mut cursor, '(')
    {
        let mut depth = 1i32;
        while cursor < sql.len() && depth > 0 {
            let ch = sql[cursor..].chars().next()?;
            cursor += ch.len_utf8();
            if ch == '(' {
                depth += 1;
            } else if ch == ')' {
                depth -= 1;
            }
        }
    }
    if consume_word_ci(sql, &mut cursor, "tablespace").is_some() {
        let _ = parse_identifier_part(sql, &mut cursor);
    }
    consume_word_ci(sql, &mut cursor, "as")?;
    skip_sql_whitespace(sql, &mut cursor);
    let start = cursor;
    let end = find_matview_query_end(sql, start);
    Some(sql.get(start..end)?.trim().to_owned())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::engine) struct RefreshMaterializedViewSpec {
    pub name: String,
    pub concurrently: bool,
    pub with_data: bool,
}

pub(in crate::engine) fn parse_refresh_materialized_view(
    statement_sql: &str,
) -> Option<RefreshMaterializedViewSpec> {
    let sql = trim_compat_statement(statement_sql);
    let mut cursor = 0usize;
    consume_word_ci(sql, &mut cursor, "refresh")?;
    consume_word_ci(sql, &mut cursor, "materialized")?;
    consume_word_ci(sql, &mut cursor, "view")?;
    let concurrently = consume_word_ci(sql, &mut cursor, "concurrently").is_some();
    let name = parse_compat_qualified_object_name(sql, &mut cursor)?;
    let mut with_data = true;
    if consume_word_ci(sql, &mut cursor, "with").is_some() {
        let no_data = consume_word_ci(sql, &mut cursor, "no").is_some();
        if consume_word_ci(sql, &mut cursor, "data").is_some() {
            with_data = !no_data;
        }
    }
    Some(RefreshMaterializedViewSpec {
        name,
        concurrently,
        with_data,
    })
}

pub(in crate::engine) fn is_drop_materialized_view_statement(statement_sql: &str) -> bool {
    let sql = trim_compat_statement(statement_sql);
    let mut cursor = 0usize;
    consume_word_ci(sql, &mut cursor, "drop").is_some()
        && consume_word_ci(sql, &mut cursor, "materialized").is_some()
        && consume_word_ci(sql, &mut cursor, "view").is_some()
}

/// Find the end of a materialized-view source query. Stops at a `WITH DATA`
/// / `WITH NO DATA` suffix or at the statement terminator, honouring
/// balanced parens + single-quoted strings.
pub(super) fn find_matview_query_end(sql: &str, start: usize) -> usize {
    let bytes = sql.as_bytes();
    let mut idx = start;
    let mut depth: i32 = 0;
    let mut in_string = false;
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
                depth -= 1;
                if depth < 0 {
                    return idx;
                }
            }
            b';' if depth == 0 => return idx,
            _ if depth == 0 && (b == b' ' || b == b'\t' || b == b'\n' || b == b'\r') => {
                // Check if we've hit a trailing "WITH [NO] DATA" clause.
                let rest = &sql[idx..];
                let trimmed = rest.trim_start();
                let lower: String = trimmed
                    .chars()
                    .take(16)
                    .collect::<String>()
                    .to_ascii_lowercase();
                if lower.starts_with("with data") || lower.starts_with("with no data") {
                    return idx;
                }
            }
            _ => {}
        }
        idx += 1;
    }
    idx
}
