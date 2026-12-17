//! Fail-closed SQL AST policy validation, portable cast canonicalization, and safe
//! `$1` / `$param` bind parameter substitution using `sqlparser::ast::VisitorMut`.
//!
//! Pinned to the exact `sqlparser` version (`0.63.0`) used by `polars-sql` so there
//! are zero parser differentials between policy enforcement and `SQLContext::execute()`.

use std::collections::HashMap;
use std::ops::ControlFlow;

use serde::Deserialize;
use sqlparser::ast::{
    DataType, Expr, Ident, ObjectName, ObjectNamePart, Statement, TableFactor, UnaryOperator,
    Value, VisitMut, VisitorMut,
};
use sqlparser::dialect::GenericDialect;
use sqlparser::parser::Parser;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SqlPolicy {
    #[default]
    Trusted,
    Restricted,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum SqlParamValue {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    String(String),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum SqlParams {
    Positional(Vec<SqlParamValue>),
    Named(HashMap<String, SqlParamValue>),
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SqlOptions {
    #[serde(default)]
    pub policy: SqlPolicy,
    #[serde(default)]
    pub params: Option<SqlParams>,
}

const BLOCKED_FILE_FUNCTIONS: &[&str] = &[
    "read_parquet",
    "read_csv",
    "read_ndjson",
    "read_ipc",
    "read_json",
    "scan_parquet",
    "scan_csv",
    "scan_ndjson",
    "scan_ipc",
];

fn make_custom_type(name: &str) -> DataType {
    DataType::Custom(
        ObjectName(vec![ObjectNamePart::Identifier(Ident::new(name))]),
        Vec::new(),
    )
}

fn canonicalize_data_type(dt: &mut DataType) {
    match dt {
        DataType::UInt8 => *dt = make_custom_type("UTINYINT"),
        DataType::UInt16 => *dt = make_custom_type("USMALLINT"),
        DataType::UInt32 => *dt = make_custom_type("UINTEGER"),
        DataType::UInt64 => *dt = make_custom_type("UBIGINT"),
        DataType::String(_) | DataType::Text => {
            *dt = DataType::Varchar(None);
        }
        DataType::Custom(obj_name, mods) if mods.is_empty() && obj_name.0.len() == 1 => {
            if let Some(ident) = obj_name.0[0].as_ident() {
                match ident.value.to_ascii_uppercase().as_str() {
                    "UINT8" => *dt = make_custom_type("UTINYINT"),
                    "UINT16" => *dt = make_custom_type("USMALLINT"),
                    "UINT32" => *dt = make_custom_type("UINTEGER"),
                    "UINT64" => *dt = make_custom_type("UBIGINT"),
                    "STRING" | "TEXT" => *dt = DataType::Varchar(None),
                    _ => {}
                }
            }
        }
        _ => {}
    }
}

fn param_to_expr(val: &SqlParamValue) -> Result<Expr, String> {
    match val {
        SqlParamValue::Null => Ok(Expr::Value(Value::Null.into())),
        SqlParamValue::Bool(b) => Ok(Expr::Value(Value::Boolean(*b).into())),
        SqlParamValue::Int(n) => {
            if *n < 0 {
                Ok(Expr::UnaryOp {
                    op: UnaryOperator::Minus,
                    expr: Box::new(Expr::Value(
                        Value::Number(n.unsigned_abs().to_string(), false).into(),
                    )),
                })
            } else {
                Ok(Expr::Value(Value::Number(n.to_string(), false).into()))
            }
        }
        SqlParamValue::Float(f) => {
            if !f.is_finite() {
                return Err(format!("SQL bind parameter float must be finite, got {f}"));
            }
            let format_float = |v: f64| -> String {
                let mut s = v.to_string();
                if !s.contains('.') && !s.contains('e') && !s.contains('E') {
                    s.push_str(".0");
                }
                s
            };
            if f.is_sign_negative() && *f != 0.0 {
                Ok(Expr::UnaryOp {
                    op: UnaryOperator::Minus,
                    expr: Box::new(Expr::Value(
                        Value::Number(format_float(f.abs()), false).into(),
                    )),
                })
            } else {
                Ok(Expr::Value(Value::Number(format_float(*f), false).into()))
            }
        }
        SqlParamValue::String(s) => Ok(Expr::Value(Value::SingleQuotedString(s.clone()).into())),
    }
}

fn resolve_placeholder(raw: &str, params: Option<&SqlParams>) -> Result<Expr, String> {
    let params = params.ok_or_else(|| {
        format!("SQL query contains placeholder '{raw}' but no params were provided")
    })?;

    let stripped = raw
        .strip_prefix('$')
        .or_else(|| raw.strip_prefix(':'))
        .unwrap_or(raw);

    match params {
        SqlParams::Positional(list) => {
            let idx_1based: usize = stripped.parse().map_err(|_| {
                format!("positional params require numeric placeholders like $1, got '{raw}'")
            })?;
            if idx_1based == 0 || idx_1based > list.len() {
                return Err(format!(
                    "SQL placeholder '{raw}' out of range (provided {} positional params)",
                    list.len()
                ));
            }
            param_to_expr(&list[idx_1based - 1])
        }
        SqlParams::Named(map) => {
            let val = map
                .get(stripped)
                .or_else(|| map.get(raw))
                .ok_or_else(|| format!("missing named SQL bind parameter '{raw}'"))?;
            param_to_expr(val)
        }
    }
}

struct SqlPolicyVisitor<'a> {
    restricted: bool,
    params: Option<&'a SqlParams>,
    bind_placeholders: bool,
}

impl VisitorMut for SqlPolicyVisitor<'_> {
    type Break = String;

    fn pre_visit_table_factor(
        &mut self,
        table_factor: &mut TableFactor,
    ) -> ControlFlow<Self::Break> {
        if self.restricted {
            match table_factor {
                TableFactor::Table {
                    name, args: None, ..
                } => {
                    // Reject single-quoted file paths in FROM (e.g., `SELECT * FROM 'secret.parquet'`).
                    if name.0.iter().any(|part| {
                        part.as_ident()
                            .is_some_and(|id| id.quote_style == Some('\''))
                    }) {
                        return ControlFlow::Break(format!(
                            "SQL policy 'restricted' blocked quoted file path table reference '{name}'"
                        ));
                    }
                    // Reject direct table references that resemble blocked file functions.
                    let lower = name.to_string().to_ascii_lowercase();
                    if BLOCKED_FILE_FUNCTIONS.contains(&lower.as_str()) {
                        return ControlFlow::Break(format!(
                            "SQL policy 'restricted' blocked table reference '{name}'"
                        ));
                    }
                }
                TableFactor::Table {
                    name,
                    args: Some(_),
                    ..
                } => {
                    return ControlFlow::Break(format!(
                        "SQL policy 'restricted' blocked table-valued function '{name}(...)'"
                    ));
                }
                TableFactor::Derived { .. }
                | TableFactor::NestedJoin { .. }
                | TableFactor::Pivot { .. }
                | TableFactor::Unpivot { .. } => {}
                other => {
                    return ControlFlow::Break(format!(
                        "SQL policy 'restricted' blocked unsupported table factor: {other}"
                    ));
                }
            }
        }
        ControlFlow::Continue(())
    }

    fn pre_visit_expr(&mut self, expr: &mut Expr) -> ControlFlow<Self::Break> {
        if self.restricted
            && let Expr::Function(func) = expr
        {
            let fn_name = func.name.to_string().to_ascii_lowercase();
            if BLOCKED_FILE_FUNCTIONS.contains(&fn_name.as_str()) {
                return ControlFlow::Break(format!(
                    "SQL policy 'restricted' blocked file-reading function '{}'",
                    func.name
                ));
            }
        }

        if let Expr::Cast { data_type, .. } = expr {
            canonicalize_data_type(data_type);
        }

        if self.bind_placeholders
            && let Expr::Value(val_with_span) = expr
            && let Value::Placeholder(ph) = &val_with_span.value
        {
            match resolve_placeholder(ph, self.params) {
                Ok(replacement) => {
                    *expr = replacement;
                }
                Err(err) => return ControlFlow::Break(err),
            }
        }

        ControlFlow::Continue(())
    }
}

fn may_contain_portable_cast_alias(query: &str) -> bool {
    // Polars SQL natively handles UINT16/UINT32/UINT64/STRING/TEXT, but maps UINT8 -> UInt64
    // (Postgres pguint 8-byte convention). Only UINT8 needs trusted-mode AST canonicalization.
    query.to_ascii_uppercase().contains("UINT8")
}

/// Validates and normalizes `query` according to `opts` before passing it to Polars `SQLContext`.
///
/// - Under `SqlPolicy::Restricted`, **always** runs the full fail-closed `sqlparser` AST gate
///   (never bypassed).
/// - Under `SqlPolicy::Trusted` with `params: None`, skips the redundant pre-parse when no
///   portable cast alias keyword (`UINT8`..`UINT64`, `STRING`, `TEXT`) appears in the query;
///   any match falls through to the exact AST `VisitorMut` pass so literals/comments are handled safely.
pub fn prepare_sql(query: &str, opts: &SqlOptions) -> Result<String, String> {
    prepare_sql_inner(query, opts, true)
}

/// Prepares `query` for Polars 2.2's native `SQLContext::execute_with_params()`.
///
/// - Under `SqlPolicy::Restricted`, always runs the full fail-closed `sqlparser` AST gate
///   while preserving placeholders (`?`, `$1`, `$name`, `:name`) for native `QueryParams`.
/// - Under `SqlPolicy::Trusted`, skips redundant pre-parsing unless `UINT8` cast
///   canonicalization is needed (zero double-parsing even with bind parameters).
pub fn prepare_sql_for_execution(query: &str, opts: &SqlOptions) -> Result<String, String> {
    prepare_sql_inner(query, opts, false)
}

fn prepare_sql_inner(
    query: &str,
    opts: &SqlOptions,
    bind_placeholders: bool,
) -> Result<String, String> {
    if opts.policy == SqlPolicy::Trusted
        && (!bind_placeholders || opts.params.is_none())
        && !may_contain_portable_cast_alias(query)
    {
        return Ok(query.to_string());
    }

    let dialect = GenericDialect {};
    let parsed = Parser::parse_sql(&dialect, query);

    let mut statements = match parsed {
        Ok(stmts) => stmts,
        Err(err) => {
            if opts.policy == SqlPolicy::Restricted || (bind_placeholders && opts.params.is_some())
            {
                return Err(format!("SQL parse failed: {err}"));
            }
            // Trusted mode: pass through verbatim to Polars SQLContext.
            return Ok(query.to_string());
        }
    };

    if opts.policy == SqlPolicy::Restricted {
        if statements.len() != 1 {
            return Err(format!(
                "SQL policy 'restricted' requires exactly 1 statement, got {}",
                statements.len()
            ));
        }
        if !matches!(statements[0], Statement::Query(_)) {
            return Err(
                "SQL policy 'restricted' only allows read-only SELECT queries (DDL, DML, and COPY are blocked)"
                    .to_string(),
            );
        }
    }

    let mut visitor = SqlPolicyVisitor {
        restricted: opts.policy == SqlPolicy::Restricted,
        params: opts.params.as_ref(),
        bind_placeholders,
    };

    if let ControlFlow::Break(err) = statements.visit(&mut visitor) {
        return Err(err);
    }

    Ok(statements
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restricted_policy_blocks_file_scans_copy_ddl_and_stacked_queries() {
        let restricted = SqlOptions {
            policy: SqlPolicy::Restricted,
            params: None,
        };

        let blocked_cases = [
            "SELECT * FROM 'secret.parquet'",
            "SELECT * FROM read_parquet('secret.parquet')",
            "SELECT * FROM read_csv('/etc/passwd')",
            "SELECT * FROM read_ndjson('data.ndjson')",
            "SELECT * FROM read_ipc('data.ipc')",
            "SELECT * FROM generate_series(1, 5)",
            "COPY (SELECT * FROM self) TO 'out.parquet'",
            "CREATE TABLE evil AS SELECT 1",
            "DROP TABLE self",
            "INSERT INTO self VALUES (1)",
            "DELETE FROM self",
            "SELECT 1; SELECT 2",
            "SELECT * FROM self WHERE x IN (SELECT a FROM read_parquet('x.parquet'))",
        ];

        for sql in blocked_cases {
            assert!(
                prepare_sql(sql, &restricted).is_err(),
                "expected restricted policy to reject: {sql}"
            );
        }
    }

    #[test]
    fn restricted_policy_allows_ctes_joins_derived_and_quoted_identifiers() {
        let restricted = SqlOptions {
            policy: SqlPolicy::Restricted,
            params: None,
        };

        let sql = r#"
            WITH cte AS (
                SELECT "Asset ID", CAST("type" AS UINT32) AS t, CAST("order" AS STRING) AS o
                FROM self
            )
            SELECT c."Asset ID", c.t, c.o, l.label
            FROM cte AS c
            LEFT JOIN lookup_tbl AS l ON c.o = l.key
        "#;

        let prepared = prepare_sql(sql, &restricted).expect("should allow CTE + JOIN");
        assert!(prepared.contains("\"Asset ID\""));
        assert!(prepared.contains("\"type\""));
        assert!(prepared.contains("\"order\""));
        assert!(prepared.contains("UINTEGER"));
        assert!(prepared.contains("VARCHAR"));
    }

    #[test]
    fn binds_positional_and_named_params_safely_against_sql_injection() {
        let positional = SqlOptions {
            policy: SqlPolicy::Restricted,
            params: Some(SqlParams::Positional(vec![
                SqlParamValue::String("O'Brien'; DROP TABLE self; --".to_string()),
                SqlParamValue::Int(-42),
                SqlParamValue::Bool(true),
                SqlParamValue::Null,
            ])),
        };
        let out = prepare_sql(
            "SELECT COALESCE(note, $4) FROM self WHERE name = $1 AND offset = $2 AND active = $3",
            &positional,
        )
        .unwrap();
        // Single quote must be escaped as '' inside a single string literal.
        assert!(out.contains("'O''Brien''; DROP TABLE self; --'"));
        assert!(out.contains("-42"));
        assert!(out.contains("true"));
        assert!(out.contains("NULL"));

        let mut map = HashMap::new();
        map.insert("min_len".to_string(), SqlParamValue::Float(12.5));
        map.insert("divisor".to_string(), SqlParamValue::Float(2.0));
        map.insert("neg_whole".to_string(), SqlParamValue::Float(-3.0));
        let named = SqlOptions {
            policy: SqlPolicy::Restricted,
            params: Some(SqlParams::Named(map)),
        };
        let out2 = prepare_sql(
            "SELECT 1 / $divisor, $neg_whole FROM self WHERE length_m >= $min_len",
            &named,
        )
        .unwrap();
        assert!(out2.contains("12.5"));
        assert!(out2.contains("1 / 2.0"), "whole float lost decimal: {out2}");
        assert!(
            out2.contains("-3.0"),
            "negative whole float lost decimal: {out2}"
        );
    }

    #[test]
    fn canonicalizes_all_portable_cast_aliases() {
        let opts = SqlOptions::default();
        let sql = "SELECT CAST(a AS UINT8), CAST(b AS UINT16), CAST(c AS UINT32), CAST(d AS UINT64), CAST(e AS TEXT), CAST(f AS STRING) FROM self";
        let out = prepare_sql(sql, &opts).unwrap();
        assert!(out.contains("UTINYINT"));
        assert!(out.contains("USMALLINT"));
        assert!(out.contains("UINTEGER"));
        assert!(out.contains("UBIGINT"));
        assert!(out.contains("VARCHAR"));

        // Trusted fast path passes standard SQL verbatim without double-parsing
        let simple = "SELECT id, val FROM self WHERE id > 10";
        assert_eq!(prepare_sql(simple, &opts).unwrap(), simple);

        // False-positive substring matches inside string literals, comments, quoted identifiers,
        // and mixed-case SQL fall through to the exact AST rewriter and preserve semantics safely.
        let in_literal = "SELECT 'UINT8 and STRING' AS note FROM self";
        let out_lit = prepare_sql(in_literal, &opts).unwrap();
        assert!(out_lit.contains("'UINT8 and STRING'"));

        let in_comment = "SELECT id /* UINT8 */ FROM self";
        let out_cmt = prepare_sql(in_comment, &opts).unwrap();
        assert!(out_cmt.contains("SELECT id FROM self"));

        let in_ident = r#"SELECT "UINT8" FROM self"#;
        let out_ident = prepare_sql(in_ident, &opts).unwrap();
        assert!(out_ident.contains("\"UINT8\""));

        let mixed = "SELECT cast(a as uInT8), CAST(b AS tExT) FROM self";
        let out_mixed = prepare_sql(mixed, &opts).unwrap();
        assert!(out_mixed.contains("UTINYINT"));
        assert!(out_mixed.contains("VARCHAR"));
    }
}
