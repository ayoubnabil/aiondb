use super::*;

pub(in crate::engine) fn parse_drop_role_names(statement_sql: &str) -> Option<(Vec<String>, bool)> {
    let sql = trim_compat_statement(statement_sql);
    let mut cursor = 0usize;
    consume_word_ci(sql, &mut cursor, "drop")?;
    if consume_word_ci(sql, &mut cursor, "role").is_none()
        && consume_word_ci(sql, &mut cursor, "user").is_none()
        && consume_word_ci(sql, &mut cursor, "group").is_none()
    {
        return None;
    }
    let if_exists = if consume_word_ci(sql, &mut cursor, "if").is_some() {
        consume_word_ci(sql, &mut cursor, "exists")?;
        true
    } else {
        false
    };

    let mut role_names = Vec::new();
    loop {
        role_names.push(parse_identifier_part(sql, &mut cursor)?);
        skip_sql_whitespace(sql, &mut cursor);
        if sql.get(cursor..)?.starts_with(',') {
            cursor += 1;
            continue;
        }
        break;
    }
    skip_sql_whitespace(sql, &mut cursor);
    if cursor != sql.len() {
        return None;
    }
    Some((role_names, if_exists))
}

pub(in crate::engine) fn role_membership_has_admin_option(statement_sql: &str) -> bool {
    let sql = trim_compat_statement(statement_sql);
    find_ascii_case_insensitive(sql, "with admin option").is_some()
}

pub(in crate::engine) fn parse_granted_by_role(statement_sql: &str) -> Option<String> {
    let sql = trim_compat_statement(statement_sql);
    let mut cursor = find_ascii_case_insensitive(sql, "granted by")?;
    consume_word_ci(sql, &mut cursor, "granted")?;
    consume_word_ci(sql, &mut cursor, "by")?;
    parse_identifier_part(sql, &mut cursor)
}

pub(in crate::engine) fn parse_compat_revoke_role_option(
    statement_sql: &str,
) -> Option<ParsedCompatRevokeRoleOption> {
    let sql = trim_compat_statement(statement_sql);
    let mut cursor = 0usize;
    consume_word_ci(sql, &mut cursor, "revoke")?;

    let option_kind = parse_identifier_part(sql, &mut cursor)?;
    if !option_kind.eq_ignore_ascii_case("admin")
        && !option_kind.eq_ignore_ascii_case("grant")
        && !option_kind.eq_ignore_ascii_case("inherit")
        && !option_kind.eq_ignore_ascii_case("set")
    {
        return None;
    }
    consume_word_ci(sql, &mut cursor, "option")?;
    consume_word_ci(sql, &mut cursor, "for")?;
    let granted_role = parse_identifier_part(sql, &mut cursor)?;
    consume_word_ci(sql, &mut cursor, "from")?;
    let grantee = parse_identifier_part(sql, &mut cursor)?;

    let mut grantor = None;
    if let Some(granted_by_pos) = find_ascii_case_insensitive(sql, "granted by") {
        cursor = granted_by_pos;
        consume_word_ci(sql, &mut cursor, "granted")?;
        consume_word_ci(sql, &mut cursor, "by")?;
        grantor = Some(parse_identifier_part(sql, &mut cursor)?);
    }

    let cascade = parse_identifier_part(sql, &mut cursor)
        .is_some_and(|word| word.eq_ignore_ascii_case("cascade"));
    Some(ParsedCompatRevokeRoleOption {
        granted_role,
        grantee,
        grantor,
        cascade,
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(in crate::engine) struct ParsedCompatRevokeRoleOption {
    pub granted_role: String,
    pub grantee: String,
    pub grantor: Option<String>,
    pub cascade: bool,
}
