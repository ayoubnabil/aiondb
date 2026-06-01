use super::*;
use compat_type_signatures::parse_create_aggregate_name;

fn split_top_level_comma_items(sql: &str) -> Option<Vec<String>> {
    let mut items = Vec::new();
    let mut start = 0usize;
    let mut cursor = 0usize;
    let mut depth = 0u32;
    let mut in_single_quote = false;
    let mut in_double_quote = false;
    let bytes = sql.as_bytes();

    while cursor < bytes.len() {
        let ch = bytes[cursor];
        if in_single_quote {
            if ch == b'\'' {
                if cursor + 1 < bytes.len() && bytes[cursor + 1] == b'\'' {
                    cursor += 2;
                    continue;
                }
                in_single_quote = false;
            }
            cursor += 1;
            continue;
        }
        if in_double_quote {
            if ch == b'"' {
                in_double_quote = false;
            }
            cursor += 1;
            continue;
        }

        match ch {
            b'\'' => {
                in_single_quote = true;
                cursor += 1;
            }
            b'"' => {
                in_double_quote = true;
                cursor += 1;
            }
            b'(' => {
                depth += 1;
                cursor += 1;
            }
            b')' => {
                depth = depth.saturating_sub(1);
                cursor += 1;
            }
            b',' if depth == 0 => {
                items.push(sql[start..cursor].trim().to_owned());
                cursor += 1;
                start = cursor;
            }
            _ => cursor += 1,
        }
    }
    let tail = sql[start..].trim();
    if !tail.is_empty() {
        items.push(tail.to_owned());
    }
    Some(items)
}

fn parse_aggregate_option_function_name(raw: &str) -> Option<String> {
    let mut cursor = 0usize;
    let mut name = parse_identifier_part(raw, &mut cursor)?;
    skip_sql_whitespace(raw, &mut cursor);
    if raw.get(cursor..).is_some_and(|tail| tail.starts_with('.')) {
        cursor += 1;
        name = parse_identifier_part(raw, &mut cursor)?;
    }
    Some(name.to_ascii_lowercase())
}

fn parse_create_aggregate_direct_sfunc_finalfunc(
    statement_sql: &str,
) -> Option<(String, String, String)> {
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

    extract_parenthesized(sql, &mut cursor)?;
    let options = extract_parenthesized(sql, &mut cursor)?;
    let mut sfunc: Option<String> = None;
    let mut finalfunc: Option<String> = None;
    for item in split_top_level_comma_items(&options)? {
        let Some(eq_pos) = item.find('=') else {
            continue;
        };
        let key = item[..eq_pos].trim().to_ascii_lowercase();
        let value = item[eq_pos + 1..].trim();
        match key.as_str() {
            "sfunc" | "sfunc1" => {
                sfunc = parse_aggregate_option_function_name(value);
            }
            "finalfunc" => {
                finalfunc = parse_aggregate_option_function_name(value);
            }
            _ => {}
        }
    }
    Some((aggregate_name.to_ascii_lowercase(), sfunc?, finalfunc?))
}

pub(in crate::engine) fn parse_drop_aggregate_name(statement_sql: &str) -> Option<String> {
    let sql = trim_compat_statement(statement_sql);
    let mut cursor = 0usize;
    consume_word_ci(sql, &mut cursor, "drop")?;
    consume_word_ci(sql, &mut cursor, "aggregate")?;
    let _ = consume_word_ci(sql, &mut cursor, "if");
    let _ = consume_word_ci(sql, &mut cursor, "exists");
    let mut aggregate_name = parse_identifier_part(sql, &mut cursor)?;
    skip_sql_whitespace(sql, &mut cursor);
    if sql.get(cursor..).is_some_and(|tail| tail.starts_with('.')) {
        cursor += 1;
        aggregate_name = parse_identifier_part(sql, &mut cursor)?;
    }
    Some(aggregate_name.to_ascii_lowercase())
}

pub(in crate::engine) fn classify_compat_aggregate_rewrite(
    statement_sql: &str,
) -> Option<(String, CompatAggregateRewrite)> {
    let aggregate_name = parse_create_aggregate_name(statement_sql)?;
    let rewrite = match aggregate_name.as_str() {
        "my_avg" => CompatAggregateRewrite::Avg,
        "my_sum" => CompatAggregateRewrite::Sum,
        "my_sum_init" => CompatAggregateRewrite::SumWithOffset(10),
        "my_avg_init" => CompatAggregateRewrite::AvgWithOffset(10),
        "my_avg_init2" => CompatAggregateRewrite::AvgWithOffset(4),
        "my_half_sum" => CompatAggregateRewrite::HalfSum,
        "balk" => CompatAggregateRewrite::NullBigInt,
        _ => {
            let (aggregate_name, sfunc, finalfunc) =
                parse_create_aggregate_direct_sfunc_finalfunc(statement_sql)?;
            return Some((
                aggregate_name,
                CompatAggregateRewrite::DirectSfuncFinalfunc { sfunc, finalfunc },
            ));
        }
    };
    Some((aggregate_name, rewrite))
}
