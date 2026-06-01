use super::*;

pub(in crate::engine) fn parse_drop_type_or_domain_name(
    statement_sql: &str,
    target: &str,
) -> Option<ParsedCompatDropTypeOrDomain> {
    let sql = trim_compat_statement(statement_sql);
    let mut cursor = 0usize;
    consume_word_ci(sql, &mut cursor, "drop")?;
    consume_word_ci(sql, &mut cursor, target)?;
    let if_exists = if consume_word_ci(sql, &mut cursor, "if").is_some() {
        consume_word_ci(sql, &mut cursor, "exists")?;
        true
    } else {
        false
    };

    let mut schema_name = None;
    let mut object_name = parse_identifier_part(sql, &mut cursor)?;
    skip_sql_whitespace(sql, &mut cursor);
    if sql.get(cursor..)?.starts_with('.') {
        schema_name = Some(object_name);
        cursor += 1;
        object_name = parse_identifier_part(sql, &mut cursor)?;
    }

    // Accept optional trailing clauses and comma-separated names. For
    // compatibility tracking we only need the first object name.
    let tail = sql.get(cursor..).unwrap_or_default();
    let cascade = find_ascii_case_insensitive(tail, "cascade").is_some();
    Some(ParsedCompatDropTypeOrDomain {
        schema_name: schema_name.map(|name| name.to_ascii_lowercase()),
        object_name: object_name.to_ascii_lowercase(),
        if_exists,
        cascade,
    })
}

pub(in crate::engine) fn parse_drop_function_cascade_name(statement_sql: &str) -> Option<String> {
    let sql = statement_sql.trim();
    let mut cursor = 0usize;
    consume_word_ci(sql, &mut cursor, "drop")?;
    consume_word_ci(sql, &mut cursor, "function")?;
    let _ = consume_word_ci(sql, &mut cursor, "if").and_then(|()| {
        consume_word_ci(sql, &mut cursor, "exists")?;
        Some(())
    });
    let function_name = parse_type_reference(sql, &mut cursor)?;
    skip_sql_whitespace(sql, &mut cursor);
    if sql.get(cursor..)?.starts_with('(') {
        let mut depth = 0usize;
        while cursor < sql.len() {
            let ch = sql[cursor..].chars().next()?;
            cursor += ch.len_utf8();
            if ch == '(' {
                depth += 1;
            } else if ch == ')' {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    break;
                }
            }
        }
    }
    find_ascii_case_insensitive(sql, " cascade")?;
    Some(function_name.to_ascii_lowercase())
}

pub(in crate::engine) fn parse_drop_if_exists_sql_tail(statement_sql: &str) -> Option<&str> {
    let sql = trim_compat_statement(statement_sql);
    let idx = find_ascii_case_insensitive(sql, "if exists")?;
    sql.get(idx + "if exists".len()..).map(str::trim_start)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::engine) struct ParsedCompatDropTypeOrDomain {
    pub schema_name: Option<String>,
    pub object_name: String,
    pub if_exists: bool,
    pub cascade: bool,
}
