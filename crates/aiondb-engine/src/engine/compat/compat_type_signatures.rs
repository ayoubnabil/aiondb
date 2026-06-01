use super::*;

pub(in crate::engine) fn parse_qualified_type_reference(
    sql: &str,
    cursor: &mut usize,
) -> Option<ParsedCompatTypeRef> {
    let mut schema_name = None;
    let mut type_name = parse_identifier_part(sql, cursor)?;
    skip_sql_whitespace(sql, cursor);
    if sql.get(*cursor..)?.starts_with('.') {
        schema_name = Some(type_name.to_ascii_lowercase());
        *cursor += 1;
        type_name = parse_identifier_part(sql, cursor)?;
        skip_sql_whitespace(sql, cursor);
    }
    while sql.get(*cursor..).is_some_and(|rest| rest.starts_with('[')) {
        *cursor += 1;
        skip_sql_whitespace(sql, cursor);
        while *cursor < sql.len() {
            let ch = sql[*cursor..].chars().next()?;
            if ch == ']' {
                *cursor += 1;
                break;
            }
            *cursor += ch.len_utf8();
        }
        type_name.push_str("[]");
        skip_sql_whitespace(sql, cursor);
    }
    Some(ParsedCompatTypeRef {
        schema_name,
        type_name: type_name.to_ascii_lowercase(),
    })
}

pub(in crate::engine) fn parse_type_ref_list_until_rparen(
    sql: &str,
    cursor: &mut usize,
    allow_none: bool,
) -> Option<Vec<ParsedCompatTypeRef>> {
    let mut refs = Vec::new();
    skip_sql_whitespace(sql, cursor);
    if !sql.get(*cursor..)?.starts_with('(') {
        return None;
    }
    *cursor += 1;
    loop {
        skip_sql_whitespace(sql, cursor);
        if sql.get(*cursor..).is_some_and(|rest| rest.starts_with(')')) {
            *cursor += 1;
            break;
        }
        if sql.get(*cursor..).is_some_and(|rest| rest.starts_with('*')) {
            *cursor += 1;
            skip_sql_whitespace(sql, cursor);
            if sql.get(*cursor..).is_some_and(|rest| rest.starts_with(')')) {
                *cursor += 1;
                break;
            }
            return None;
        }
        let start = *cursor;
        let parsed = parse_qualified_type_reference(sql, cursor).or_else(|| {
            if allow_none {
                let token = parse_identifier_part(sql, cursor)?;
                if token.eq_ignore_ascii_case("none") {
                    return Some(ParsedCompatTypeRef {
                        schema_name: None,
                        type_name: "none".to_owned(),
                    });
                }
            }
            None
        });
        if let Some(type_ref) = parsed {
            if type_ref.type_name != "none" {
                refs.push(type_ref);
            }
        } else if *cursor == start {
            return None;
        }
        skip_sql_whitespace(sql, cursor);
        if sql.get(*cursor..).is_some_and(|rest| rest.starts_with(',')) {
            *cursor += 1;
            continue;
        }
        if sql.get(*cursor..).is_some_and(|rest| rest.starts_with(')')) {
            *cursor += 1;
            break;
        }
        return None;
    }
    Some(refs)
}

pub(in crate::engine) fn parse_drop_function_if_exists_signature(
    statement_sql: &str,
) -> Option<(String, Vec<ParsedCompatTypeRef>)> {
    let sql = trim_compat_statement(statement_sql);
    let mut cursor = 0usize;
    consume_word_ci(sql, &mut cursor, "drop")?;
    consume_word_ci(sql, &mut cursor, "function")?;
    consume_word_ci(sql, &mut cursor, "if")?;
    consume_word_ci(sql, &mut cursor, "exists")?;
    let function_name = parse_type_reference(sql, &mut cursor)?.to_ascii_lowercase();
    let arg_types = parse_type_ref_list_until_rparen(sql, &mut cursor, false).unwrap_or_default();
    Some((function_name, arg_types))
}

pub(in crate::engine) fn parse_drop_aggregate_if_exists_signature(
    statement_sql: &str,
) -> Option<(String, Vec<ParsedCompatTypeRef>)> {
    let sql = trim_compat_statement(statement_sql);
    let mut cursor = 0usize;
    consume_word_ci(sql, &mut cursor, "drop")?;
    consume_word_ci(sql, &mut cursor, "aggregate")?;
    consume_word_ci(sql, &mut cursor, "if")?;
    consume_word_ci(sql, &mut cursor, "exists")?;
    let mut aggregate_name = parse_identifier_part(sql, &mut cursor)?;
    skip_sql_whitespace(sql, &mut cursor);
    if sql.get(cursor..).is_some_and(|rest| rest.starts_with('.')) {
        cursor += 1;
        aggregate_name = parse_identifier_part(sql, &mut cursor)?;
    }
    let arg_types = parse_type_ref_list_until_rparen(sql, &mut cursor, false).unwrap_or_default();
    Some((aggregate_name.to_ascii_lowercase(), arg_types))
}

pub(super) fn parse_create_aggregate_name(statement_sql: &str) -> Option<String> {
    let sql = trim_compat_statement(statement_sql);
    let mut cursor = 0usize;
    consume_word_ci(sql, &mut cursor, "create")?;
    consume_word_ci(sql, &mut cursor, "aggregate")?;
    let mut aggregate_name = parse_identifier_part(sql, &mut cursor)?;
    skip_sql_whitespace(sql, &mut cursor);
    if sql.get(cursor..).is_some_and(|tail| tail.starts_with('.')) {
        cursor += 1;
        aggregate_name = parse_identifier_part(sql, &mut cursor)?;
    }
    Some(aggregate_name.to_ascii_lowercase())
}

pub(in crate::engine) fn parse_drop_cast_if_exists_types(
    statement_sql: &str,
) -> Option<(ParsedCompatTypeRef, ParsedCompatTypeRef)> {
    let sql = trim_compat_statement(statement_sql);
    let mut cursor = 0usize;
    consume_word_ci(sql, &mut cursor, "drop")?;
    consume_word_ci(sql, &mut cursor, "cast")?;
    consume_word_ci(sql, &mut cursor, "if")?;
    consume_word_ci(sql, &mut cursor, "exists")?;
    skip_sql_whitespace(sql, &mut cursor);
    if !sql.get(cursor..)?.starts_with('(') {
        return None;
    }
    cursor += 1;
    let source = parse_qualified_type_reference(sql, &mut cursor)?;
    consume_word_ci(sql, &mut cursor, "as")?;
    let target = parse_qualified_type_reference(sql, &mut cursor)?;
    Some((source, target))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::engine) struct ParsedCompatTypeRef {
    pub schema_name: Option<String>,
    pub type_name: String,
}
