//! Generic SQL-over-HTTP endpoint (`POST /api/v1/query`).
//!
//! Shares authentication, session startup, limits, and parameter rewriting
//! with the Neo4j query API wrapper in the parent module.

use std::sync::Arc;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use tracing::{error, warn};

use aiondb_engine::{DbError, Engine, QueryEngine, SessionHandle, SqlState, StatementResult};

use super::{
    execute_rewritten_statement, internal_error, map_db_error_status, parse_basic_auth,
    rewrite_named_parameters, startup_query_api_session, validate_statement_and_parameters,
    value_to_json, QUERY_API_TIMEOUT,
};
use crate::ObservabilityState;

/// `/api/v1/query` executes against the engine's default database.
const QUERY_API_DEFAULT_DATABASE: &str = "default";
/// Explicit cap on rows returned by `/api/v1/query`; larger results must be
/// paginated with LIMIT/OFFSET by the caller. Kept below the engine's
/// per-session `max_result_rows` default (10 000) so this endpoint contract
/// holds regardless of engine limit configuration.
const QUERY_API_MAX_RESPONSE_ROWS: usize = 5_000;

#[derive(Deserialize)]
pub(super) struct ApiQueryRequest {
    statement: String,
    #[serde(default)]
    parameters: serde_json::Map<String, serde_json::Value>,
}

pub(super) async fn api_query_handler(
    State(state): State<Arc<ObservabilityState>>,
    headers: HeaderMap,
    Json(body): Json<ApiQueryRequest>,
) -> impl IntoResponse {
    let identity = match parse_basic_auth(&headers) {
        Ok(identity) => identity,
        Err(response) => return response,
    };
    if let Err(response) = validate_statement_and_parameters(&body.statement, &body.parameters) {
        return response;
    }

    let engine = Arc::clone(state.server.engine());
    let (session, _) =
        match startup_query_api_session(&engine, QUERY_API_DEFAULT_DATABASE.to_owned(), identity)
            .await
        {
            Ok(session) => session,
            Err(response) => return response,
        };

    let execute = tokio::task::spawn_blocking({
        let engine = Arc::clone(&engine);
        let session = session.clone();
        move || execute_api_statement_request(engine.as_ref(), &session, body)
    });

    let results = match tokio::time::timeout(QUERY_API_TIMEOUT, execute).await {
        Ok(Ok(results)) => results,
        Ok(Err(join_error)) => {
            let _ = engine.terminate(session);
            error!(%join_error, "api query execution worker failed");
            return internal_error("query execution failed");
        }
        Err(_) => {
            if let Err(err) = engine.cancel_session(&session) {
                warn!(%err, "failed to cancel timed-out api query session");
            }
            if let Err(err) = engine.terminate(session) {
                warn!(%err, "failed to terminate timed-out api query session");
            }
            return api_error_response(
                StatusCode::REQUEST_TIMEOUT,
                SqlState::QueryCanceled.code(),
                &format!("query timed out after {}s", QUERY_API_TIMEOUT.as_secs()),
            );
        }
    };

    if let Err(err) = engine.terminate(session) {
        warn!(%err, "failed to terminate api query session after request");
    }

    match results {
        Ok(statement_results) => api_query_results_response(statement_results),
        Err(err) => api_db_error_response(&err),
    }
}

fn api_query_results_response(results: Vec<StatementResult>) -> axum::response::Response {
    let mut primary_results = Vec::new();
    for result in results {
        match result {
            StatementResult::Notice { .. } => {}
            other => primary_results.push(other),
        }
    }
    if primary_results.len() != 1 {
        return api_error_response(
            StatusCode::BAD_REQUEST,
            SqlState::FeatureNotSupported.code(),
            "statement produced an unsupported result shape",
        );
    }
    let Some(primary_result) = primary_results.pop() else {
        return internal_error("statement produced no result");
    };
    match primary_result {
        StatementResult::Query { columns, rows } => {
            if rows.len() > QUERY_API_MAX_RESPONSE_ROWS {
                return api_error_response(
                    StatusCode::BAD_REQUEST,
                    SqlState::ProgramLimitExceeded.code(),
                    &format!(
                        "result exceeds {QUERY_API_MAX_RESPONSE_ROWS} rows; paginate with LIMIT/OFFSET"
                    ),
                );
            }
            let row_count = rows.len();
            (
                StatusCode::OK,
                Json(json!({
                    "columns": columns.into_iter().map(|column| column.name).collect::<Vec<_>>(),
                    "rows": rows.into_iter().map(|row| {
                        row.values.iter().map(value_to_json).collect::<Vec<_>>()
                    }).collect::<Vec<_>>(),
                    "rowCount": row_count,
                    "command": "SELECT",
                })),
            )
                .into_response()
        }
        StatementResult::Command { tag, rows_affected } => (
            StatusCode::OK,
            Json(json!({
                "columns": [],
                "rows": [],
                "rowCount": rows_affected,
                "command": tag,
            })),
        )
            .into_response(),
        StatementResult::CopyIn { .. } | StatementResult::CopyOut { .. } => api_error_response(
            StatusCode::BAD_REQUEST,
            SqlState::FeatureNotSupported.code(),
            "COPY is not supported by the HTTP query API",
        ),
        StatementResult::Notice { .. } => unreachable!("notices are filtered before formatting"),
    }
}

fn api_error_response(status: StatusCode, code: &str, message: &str) -> axum::response::Response {
    (
        status,
        Json(json!({
            "error": {
                "code": code,
                "message": message,
            }
        })),
    )
        .into_response()
}

fn api_db_error_response(err: &DbError) -> axum::response::Response {
    api_error_response(
        map_db_error_status(err),
        err.sqlstate().code(),
        &err.to_string(),
    )
}

fn execute_api_statement_request(
    engine: &Engine,
    session: &SessionHandle,
    request: ApiQueryRequest,
) -> Result<Vec<StatementResult>, DbError> {
    let (statement, params) = rewrite_named_parameters(request.statement, &request.parameters)
        .map_err(|message| DbError::bind_error(SqlState::InvalidParameterValue, message))?;
    // Fail fast: enforce the single-statement contract before execution so a
    // rejected batch never runs its first statements.
    let statements = aiondb_parser::parse_sql(&statement)?;
    if statements.len() != 1 {
        return Err(DbError::parse_error(
            SqlState::SyntaxError,
            "exactly one SQL statement per request",
        ));
    }
    execute_rewritten_statement(engine, session, statement, params)
}
