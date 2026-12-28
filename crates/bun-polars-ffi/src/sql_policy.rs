//! Fail-closed SQL AST policy validation and portable cast canonicalization
//! using `sqlparser::ast::VisitorMut`.
//!
//! Pinned to the exact `sqlparser` version (`0.63.0`) used by `polars-sql` so there
//! are zero parser differentials between policy enforcement and `SQLContext::execute()`.

use std::collections::{HashMap, HashSet};
use std::ops::ControlFlow;

use serde::Deserialize;
use sqlparser::ast::{
    DataType, Expr, Ident, ObjectName, ObjectNamePart, Query, SetExpr, Statement, TableFactor,
    VisitMut, VisitorMut,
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

/// Extracts unquoted, lowercased identifier parts from an `ObjectName`.
/// Fails closed if any part is single-quoted (file-path syntax) or non-identifier.
fn extract_unquoted_parts(name: &ObjectName, context: &str) -> Result<Vec<String>, String> {
    if name.0.is_empty() {
        return Err(format!("SQL policy 'restricted' blocked empty {context}"));
    }
    let mut parts = Vec::with_capacity(name.0.len());
    for part in &name.0 {
        let Some(id) = part.as_ident() else {
            return Err(format!(
                "SQL policy 'restricted' blocked non-identifier {context} '{name}'"
            ));
        };
        if id.quote_style == Some('\'') {
            return Err(format!(
                "SQL policy 'restricted' blocked quoted file path {context} '{name}'"
            ));
        }
        parts.push(id.value.to_ascii_lowercase());
    }
    Ok(parts)
}

/// Recursively verifies that a `Query`'s `SetExpr` body only uses allowlisted read-only variants.
fn validate_set_expr(body: &SetExpr) -> Result<(), String> {
    match body {
        SetExpr::Select(_) | SetExpr::Values(_) => Ok(()),
        SetExpr::Query(sub) => validate_set_expr(&sub.body),
        SetExpr::SetOperation { left, right, .. } => {
            validate_set_expr(left)?;
            validate_set_expr(right)
        }
        other => Err(format!(
            "SQL policy 'restricted' blocked unsupported query body: {other}"
        )),
    }
}

struct SqlPolicyVisitor<'a> {
    restricted: bool,
    allowed_tables: &'a HashSet<String>,
    cte_scopes: Vec<HashSet<String>>,
}

impl VisitorMut for SqlPolicyVisitor<'_> {
    type Break = String;

    fn pre_visit_query(&mut self, query: &mut Query) -> ControlFlow<Self::Break> {
        if self.restricted {
            if let Err(err) = validate_set_expr(&query.body) {
                return ControlFlow::Break(err);
            }
            let mut scope = HashSet::new();
            if let Some(with) = &query.with {
                for cte in &with.cte_tables {
                    scope.insert(cte.alias.name.value.to_ascii_lowercase());
                }
            }
            self.cte_scopes.push(scope);
        }
        ControlFlow::Continue(())
    }

    fn post_visit_query(&mut self, _query: &mut Query) -> ControlFlow<Self::Break> {
        if self.restricted {
            self.cte_scopes.pop();
        }
        ControlFlow::Continue(())
    }

    fn pre_visit_table_factor(
        &mut self,
        table_factor: &mut TableFactor,
    ) -> ControlFlow<Self::Break> {
        if self.restricted {
            match table_factor {
                TableFactor::Table {
                    name, args: None, ..
                } => {
                    let parts = match extract_unquoted_parts(name, "table reference") {
                        Ok(p) => p,
                        Err(e) => return ControlFlow::Break(e),
                    };
                    if parts.len() != 1 {
                        return ControlFlow::Break(format!(
                            "SQL policy 'restricted' blocked schema-qualified table reference '{name}'"
                        ));
                    }
                    let tbl = &parts[0];
                    if BLOCKED_FILE_FUNCTIONS.contains(&tbl.as_str()) {
                        return ControlFlow::Break(format!(
                            "SQL policy 'restricted' blocked table reference '{name}'"
                        ));
                    }
                    let is_registered = self.allowed_tables.contains(tbl);
                    let is_cte = self.cte_scopes.iter().any(|s| s.contains(tbl));
                    if !is_registered && !is_cte {
                        return ControlFlow::Break(format!(
                            "SQL policy 'restricted' blocked unregistered table reference '{name}'"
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
            let parts = match extract_unquoted_parts(&func.name, "function") {
                Ok(p) => p,
                Err(e) => return ControlFlow::Break(e),
            };
            let full = parts.join(".");
            let last = parts.last().map(String::as_str).unwrap_or("");
            if BLOCKED_FILE_FUNCTIONS.contains(&full.as_str())
                || BLOCKED_FILE_FUNCTIONS.contains(&last)
            {
                return ControlFlow::Break(format!(
                    "SQL policy 'restricted' blocked file-reading function '{}'",
                    func.name
                ));
            }
        }

        if let Expr::Cast { data_type, .. } = expr {
            canonicalize_data_type(data_type);
        }

        ControlFlow::Continue(())
    }
}

fn may_contain_portable_cast_alias(query: &str) -> bool {
    // Polars SQL natively handles UINT16/UINT32/UINT64/STRING/TEXT, but maps UINT8 -> UInt64
    // (Postgres pguint 8-byte convention). Only UINT8 needs trusted-mode AST canonicalization.
    query.to_ascii_uppercase().contains("UINT8")
}

/// Prepares `query` for Polars 2.2's native `SQLContext::execute()` / `execute_with_params()`.
///
/// - Under `SqlPolicy::Restricted`, **always** runs the full fail-closed `sqlparser` AST gate
///   (allowing only read-only `SetExpr::{Select, Query, SetOperation, Values}`, allowlisting
///   `TableFactor::Table` strictly against `allowed_tables ∪ active CTE aliases`, and blocking
///   quoted/schema-qualified file functions and table-valued functions) while preserving
///   placeholders (`?`, `$1`, `$name`, `:name`) for native `QueryParams`.
/// - Under `SqlPolicy::Trusted`, skips redundant pre-parsing unless `UINT8` cast
///   canonicalization is needed (zero double-parsing even with bind parameters).
pub fn prepare_sql_for_execution(
    query: &str,
    opts: &SqlOptions,
    allowed_tables: &HashSet<String>,
) -> Result<String, String> {
    if opts.policy == SqlPolicy::Trusted && !may_contain_portable_cast_alias(query) {
        return Ok(query.to_string());
    }

    let dialect = GenericDialect {};
    let parsed = Parser::parse_sql(&dialect, query);

    let mut statements = match parsed {
        Ok(stmts) => stmts,
        Err(err) => {
            if opts.policy == SqlPolicy::Restricted {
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
        allowed_tables,
        cte_scopes: Vec::new(),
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
    use crate::polars_compat::sql_execute_with_opts;
    use polars::prelude::*;

    fn sample_df() -> DataFrame {
        df!(
            "id" => &[1i32, 2, 3],
            "label" => &["a", "b", "c"],
            "val" => &[10.0f64, 20.0, 30.0]
        )
        .unwrap()
    }

    fn allowed(names: &[&str]) -> HashSet<String> {
        names.iter().map(|s| s.to_ascii_lowercase()).collect()
    }

    #[test]
    fn live_restricted_policy_blocks_quoted_schema_qualified_unregistered_and_dml() {
        let restricted = SqlOptions {
            policy: SqlPolicy::Restricted,
            params: None,
        };

        let blocked_cases = [
            "SELECT * FROM 'secret.parquet'",
            "SELECT * FROM read_parquet('secret.parquet')",
            r#"SELECT * FROM "read_parquet"('secret.parquet')"#,
            r#"SELECT * FROM pl."read_parquet"('secret.parquet')"#,
            r#"SELECT "read_parquet"('secret.parquet') FROM self"#,
            r#"SELECT pl."read_csv"('/etc/passwd') FROM self"#,
            "SELECT main.read_ndjson('data.ndjson') FROM self",
            "SELECT * FROM read_ipc('data.ipc')",
            "SELECT * FROM generate_series(1, 5)",
            "SELECT * FROM unregistered_table",
            "SELECT * FROM schema1.self",
            "WITH cte AS (SELECT id FROM self) SELECT * FROM other_unregistered",
            "SELECT * FROM (SELECT * FROM secret_tbl) AS sub",
            "COPY (SELECT * FROM self) TO 'out.parquet'",
            "CREATE TABLE evil AS SELECT 1",
            "DROP TABLE self",
            "INSERT INTO self VALUES (1, 'x', 2.0)",
            "DELETE FROM self",
            "SELECT 1; SELECT 2",
            "SELECT * FROM self WHERE id IN (SELECT id FROM read_parquet('x.parquet'))",
            "SELECT * FROM", // malformed syntax
        ];

        for sql in blocked_cases {
            let res = sql_execute_with_opts(Some(sample_df().lazy()), Vec::new(), sql, &restricted);
            assert!(
                res.is_err(),
                "expected live sql_execute_with_opts(restricted) to reject: {sql}"
            );
        }
    }

    #[test]
    fn live_restricted_policy_allows_nested_ctes_joins_setops_and_native_params() {
        let mut params = HashMap::new();
        params.insert("min_val".to_string(), SqlParamValue::Float(15.0));
        let restricted = SqlOptions {
            policy: SqlPolicy::Restricted,
            params: Some(SqlParams::Named(params)),
        };

        let lookup = df!("label" => &["a", "b", "c"], "tag" => &["x", "y", "z"]).unwrap();

        let sql = r#"
            WITH base AS (
                SELECT id, label, val FROM self WHERE val >= $min_val
            ),
            shadow AS (
                WITH inner_cte AS (
                    SELECT b.id, l.tag FROM base b JOIN lookup_tbl l ON b.label = l.label
                )
                SELECT id, tag FROM inner_cte
            )
            SELECT id, tag FROM shadow
            UNION ALL
            SELECT id, tag FROM shadow
            ORDER BY id
        "#;

        let out = sql_execute_with_opts(
            Some(sample_df().lazy()),
            vec![("lookup_tbl".to_string(), lookup.lazy())],
            sql,
            &restricted,
        )
        .expect("should allow nested CTEs, registered JOIN, UNION ALL, and params")
        .collect()
        .unwrap();

        assert_eq!(out.height(), 4);
    }

    #[test]
    fn restricted_policy_blocks_cte_out_of_scope_after_subquery() {
        let restricted = SqlOptions {
            policy: SqlPolicy::Restricted,
            params: None,
        };
        // `inner_cte` is scoped only inside `outer_cte`, not visible in the outer query
        let sql = r#"
            WITH outer_cte AS (
                WITH inner_cte AS (SELECT id FROM self)
                SELECT id FROM inner_cte
            )
            SELECT id FROM inner_cte
        "#;
        let res = sql_execute_with_opts(Some(sample_df().lazy()), Vec::new(), sql, &restricted);
        assert!(res.is_err(), "CTE alias leaked out of subquery scope");
    }

    #[test]
    fn canonicalizes_portable_cast_aliases_on_live_execution_path() {
        let opts = SqlOptions {
            policy: SqlPolicy::Trusted,
            params: None,
        };
        let empty = allowed(&[]);

        let sql = "SELECT CAST(x AS UINT8) AS a, CAST(y AS UINT16) AS b, CAST(z AS STRING) AS c FROM self";
        let out = prepare_sql_for_execution(sql, &opts, &empty).unwrap();
        assert!(out.contains("UTINYINT"));
        assert!(out.contains("USMALLINT"));
        assert!(out.contains("VARCHAR"));

        // Trusted fast-path: skips re-parse when UINT8 is absent
        let simple = "SELECT a, b FROM self WHERE a > 10";
        assert_eq!(
            prepare_sql_for_execution(simple, &opts, &empty).unwrap(),
            simple
        );
    }
}
