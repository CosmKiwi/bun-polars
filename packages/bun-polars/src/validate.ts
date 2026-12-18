import type {
  ColumnProfile,
  DataContract,
  DataFrameProfile,
  ProfileDiffReport,
  ProfileDriftFinding,
  ProfileDriftTolerances,
  ProfileOptions,
  RowPredicateRule,
  SqlOptions,
  ToRowsOptions,
  ValidationCheckResult,
  ValidationReport,
} from "./types.js";

export interface ValidatableDataFrame {
  readonly height: number;
  profile(opts?: ProfileOptions): DataFrameProfile;
  sql(query: string, extraTables?: undefined, opts?: SqlOptions): ValidatableDataFrame & Disposable;
  toRows(opts?: ToRowsOptions): Record<string, unknown>[];
  row(idx: number): Record<string, unknown>;
}

const DISALLOWED_PREDICATE_KEYWORDS =
  /\b(SELECT|UNION|COPY|DROP|DELETE|INSERT|UPDATE|CREATE|ALTER|ATTACH|PRAGMA|EXPLAIN|READ_PARQUET|READ_CSV|READ_NDJSON|READ_IPC)\b/i;

/**
 * Strips single-quoted SQL string literals so keyword/token validation only inspects
 * unquoted SQL syntax.
 */
function stripSingleQuotedLiterals(expr: string): string {
  let out = "";
  let inSingle = false;
  for (let i = 0; i < expr.length; i++) {
    const ch = expr[i];
    if (ch === "'") {
      if (inSingle && expr[i + 1] === "'") {
        i++; // escaped ''
        continue;
      }
      inSingle = !inSingle;
      out += " ";
      continue;
    }
    if (!inSingle) {
      out += ch;
    }
  }
  if (inSingle) {
    throw new Error(`Invalid contract SQL predicate (unterminated string literal): "${expr}"`);
  }
  return out;
}

/**
 * Validates that a contract row predicate is a single boolean SQL expression without
 * statement separators, comments, or disallowed DDL/DML/file-scan keywords.
 * All queries still execute under `policy: "restricted"` as defense-in-depth.
 */
export function assertSafePredicateExpr(expr: string, ruleName: string): void {
  const trimmed = expr.trim();
  if (!trimmed) {
    throw new Error(`Contract rowCheck "${ruleName}" has an empty SQL expression`);
  }
  const unquoted = stripSingleQuotedLiterals(trimmed);
  if (unquoted.includes(";") || unquoted.includes("--") || unquoted.includes("/*")) {
    throw new Error(
      `Contract rowCheck "${ruleName}" contains disallowed SQL syntax (semicolon or comment)`,
    );
  }
  const badKw = unquoted.match(DISALLOWED_PREDICATE_KEYWORDS);
  if (badKw) {
    throw new Error(
      `Contract rowCheck "${ruleName}" contains disallowed SQL keyword "${badKw[1]}"`,
    );
  }
}

function quoteIdent(ident: string): string {
  return `"${ident.replace(/"/g, '""')}"`;
}

function matchesExpectedDType(actual: string, expected: string | readonly string[]): boolean {
  const actLower = actual.toLowerCase();
  const list = typeof expected === "string" ? [expected] : expected;
  return list.some((e) => {
    const expLower = e.toLowerCase();
    return actLower === expLower || actLower.startsWith(`${expLower}[`);
  });
}

function toFiniteNumber(v: unknown): number | null {
  if (typeof v === "number" && Number.isFinite(v)) return v;
  if (typeof v === "string" && v.trim() !== "") {
    const n = Number(v);
    if (Number.isFinite(n)) return n;
  }
  return null;
}

function sqlLiteral(v: string | number | boolean): string {
  if (typeof v === "boolean") return v ? "TRUE" : "FALSE";
  if (typeof v === "number") {
    if (!Number.isFinite(v)) {
      throw new Error(`Invalid non-finite number in allowedValues: ${v}`);
    }
    return String(v);
  }
  return `'${v.replace(/'/g, "''")}'`;
}

/**
 * Validates a `DataFrame` against a JSON-serializable `DataContract`, separating
 * structural, statistical, and restricted-SQL row checks into a typed `ValidationReport`.
 */
export function validateDataFrame(
  df: ValidatableDataFrame,
  contract: DataContract,
): ValidationReport {
  const uniqueCols = (contract.columns ?? [])
    .filter((r) => r.unique === true)
    .map((r) => r.column);
  const effectiveProfileOpts: ProfileOptions = contract.profileOpts
    ? contract.profileOpts
    : {
        topK: 0,
        cardinalityColumns: uniqueCols,
      };
  const profile = df.profile(effectiveProfileOpts);
  const rowCount = profile.metadata.totalRows;
  const colMap = new Map<string, ColumnProfile>(profile.columns.map((c) => [c.name, c]));
  const checks: ValidationCheckResult[] = [];

  // 1. Table-level row count checks (structural)
  if (contract.minRows !== undefined) {
    const passed = rowCount >= contract.minRows;
    checks.push({
      name: "table.minRows",
      kind: "structural",
      passed,
      failureCount: passed ? 0 : contract.minRows - rowCount,
      message: passed
        ? undefined
        : `Row count ${rowCount} is below minRows (${contract.minRows})`,
    });
  }
  if (contract.maxRows !== undefined) {
    const passed = rowCount <= contract.maxRows;
    checks.push({
      name: "table.maxRows",
      kind: "structural",
      passed,
      failureCount: passed ? 0 : rowCount - contract.maxRows,
      message: passed
        ? undefined
        : `Row count ${rowCount} exceeds maxRows (${contract.maxRows})`,
    });
  }

  // 2. Column-level structural & statistical checks
  const pendingRowChecks: RowPredicateRule[] = [];

  for (const rule of contract.columns ?? []) {
    const required = rule.required ?? true;
    const colProf = colMap.get(rule.column);

    if (!colProf) {
      if (required) {
        checks.push({
          name: `${rule.column}.exists`,
          kind: "structural",
          column: rule.column,
          passed: false,
          failureCount: 1,
          message: `Required column "${rule.column}" is missing`,
        });
      }
      continue;
    }

    if (rule.dtype !== undefined) {
      const passed = matchesExpectedDType(colProf.dtype, rule.dtype);
      checks.push({
        name: `${rule.column}.dtype`,
        kind: "structural",
        column: rule.column,
        passed,
        failureCount: passed ? 0 : 1,
        message: passed
          ? undefined
          : `Expected dtype ${JSON.stringify(rule.dtype)}, got "${colProf.dtype}"`,
      });
    }

    if (rule.nullable === false) {
      const fails = colProf.stats.nullCount;
      checks.push({
        name: `${rule.column}.notNull`,
        kind: "structural",
        column: rule.column,
        passed: fails === 0,
        failureCount: fails,
        message: fails === 0 ? undefined : `Column "${rule.column}" has ${fails} null value(s)`,
      });
    }

    if (rule.maxNullPct !== undefined) {
      const passed = colProf.stats.nullPct <= rule.maxNullPct;
      checks.push({
        name: `${rule.column}.maxNullPct`,
        kind: "statistical",
        column: rule.column,
        passed,
        failureCount: passed ? 0 : colProf.stats.nullCount,
        message: passed
          ? undefined
          : `Null rate ${(colProf.stats.nullPct * 100).toFixed(2)}% exceeds maxNullPct ${(rule.maxNullPct * 100).toFixed(2)}%`,
      });
    }

    if (rule.unique === true) {
      const uniqueCount = colProf.stats.uniqueCount ?? 0;
      const dups = Math.max(0, colProf.stats.nonNullCount - uniqueCount);
      checks.push({
        name: `${rule.column}.unique`,
        kind: "statistical",
        column: rule.column,
        passed: dups === 0,
        failureCount: dups,
        message: dups === 0 ? undefined : `Column "${rule.column}" has ${dups} duplicate value(s)`,
      });
    }

    if (rule.min !== undefined) {
      const actualMin = toFiniteNumber(colProf.stats.min);
      const passed = colProf.stats.nonNullCount === 0 || (actualMin !== null && actualMin >= rule.min);
      checks.push({
        name: `${rule.column}.min`,
        kind: "statistical",
        column: rule.column,
        passed,
        failureCount: passed ? 0 : 1,
        message: passed
          ? undefined
          : `Minimum value ${colProf.stats.min} is below min (${rule.min})`,
      });
    }

    if (rule.max !== undefined) {
      const actualMax = toFiniteNumber(colProf.stats.max);
      const passed = colProf.stats.nonNullCount === 0 || (actualMax !== null && actualMax <= rule.max);
      checks.push({
        name: `${rule.column}.max`,
        kind: "statistical",
        column: rule.column,
        passed,
        failureCount: passed ? 0 : 1,
        message: passed
          ? undefined
          : `Maximum value ${colProf.stats.max} exceeds max (${rule.max})`,
      });
    }

    if (rule.noNaN === true) {
      const fails = colProf.stats.nanCount ?? 0;
      checks.push({
        name: `${rule.column}.noNaN`,
        kind: "statistical",
        column: rule.column,
        passed: fails === 0,
        failureCount: fails,
        message: fails === 0 ? undefined : `Column "${rule.column}" contains ${fails} NaN value(s)`,
      });
    }

    if (rule.noInf === true) {
      const fails = colProf.stats.infCount ?? 0;
      checks.push({
        name: `${rule.column}.noInf`,
        kind: "statistical",
        column: rule.column,
        passed: fails === 0,
        failureCount: fails,
        message: fails === 0 ? undefined : `Column "${rule.column}" contains ${fails} infinite value(s)`,
      });
    }

    if (rule.noEmptyStrings === true) {
      const fails = colProf.stats.emptyStringCount ?? 0;
      checks.push({
        name: `${rule.column}.noEmptyStrings`,
        kind: "statistical",
        column: rule.column,
        passed: fails === 0,
        failureCount: fails,
        message: fails === 0 ? undefined : `Column "${rule.column}" contains ${fails} empty string(s)`,
      });
    }

    if (rule.allowedValues !== undefined && rule.allowedValues.length > 0) {
      const colIdent = quoteIdent(rule.column);
      const listSql = rule.allowedValues.map(sqlLiteral).join(", ");
      pendingRowChecks.push({
        name: `${rule.column}.allowedValues`,
        expr: `${colIdent} IS NULL OR ${colIdent} IN (${listSql})`,
        sampleLimit: 5,
      });
    }
  }

  // 3. Row-level restricted SQL predicate checks
  const allRowChecks: RowPredicateRule[] = [...pendingRowChecks, ...(contract.rowChecks ?? [])];
  for (const rc of allRowChecks) {
    assertSafePredicateExpr(rc.expr, rc.name);
  }

  const batchable = allRowChecks.filter((rc) => rc.params === undefined);
  const parameterized = allRowChecks.filter((rc) => rc.params !== undefined);

  // Batch parameterless row checks into a single restricted SQL aggregation pass
  const failureCounts = new Map<RowPredicateRule, number>();
  if (batchable.length > 0) {
    if (rowCount === 0) {
      for (const rc of batchable) failureCounts.set(rc, 0);
    } else {
      const selectTerms = batchable.map(
        (rc, idx) =>
          `CAST(SUM(CASE WHEN NOT (${rc.expr}) OR (${rc.expr}) IS NULL THEN 1 ELSE 0 END) AS BIGINT) AS __f${idx}`,
      );
      using agg = df.sql(`SELECT ${selectTerms.join(", ")} FROM self`, undefined, {
        policy: "restricted",
      });
      const rec = agg.row(0);
      batchable.forEach((rc, idx) => {
        failureCounts.set(rc, Number(rec[`__f${idx}`] ?? 0));
      });
    }
  }

  // Evaluate parameterized row checks individually with their own bind params
  for (const rc of parameterized) {
    if (rowCount === 0) {
      failureCounts.set(rc, 0);
    } else {
      using agg = df.sql(
        `SELECT CAST(SUM(CASE WHEN NOT (${rc.expr}) OR (${rc.expr}) IS NULL THEN 1 ELSE 0 END) AS BIGINT) AS __f FROM self`,
        undefined,
        { policy: "restricted", params: rc.params },
      );
      failureCounts.set(rc, Number(agg.row(0).__f ?? 0));
    }
  }

  for (const rc of allRowChecks) {
    const failureCount = failureCounts.get(rc) ?? 0;
    const passed = failureCount === 0;
    let sampleRows: Record<string, unknown>[] | undefined;
    const sampleLimit = Math.min(50, Math.max(0, rc.sampleLimit ?? 5));
    if (!passed && sampleLimit > 0) {
      using bad = df.sql(
        `SELECT * FROM self WHERE NOT (${rc.expr}) OR (${rc.expr}) IS NULL LIMIT ${sampleLimit}`,
        undefined,
        { policy: "restricted", params: rc.params },
      );
      sampleRows = bad.toRows({ limit: sampleLimit, jsonSafe: true });
    }
    checks.push({
      name: rc.name,
      kind: "row",
      passed,
      failureCount,
      message: passed ? undefined : `${failureCount} row(s) failed predicate "${rc.expr}"`,
      ...(sampleRows ? { sampleRows } : {}),
    });
  }

  return {
    valid: checks.every((c) => c.passed),
    ...(contract.name ? { contractName: contract.name } : {}),
    rowCount,
    checks,
    profile,
  };
}

function sentinelKey(v: unknown): string {
  return typeof v === "string" ? `s:${v}` : `v:${String(v)}`;
}

function findTopKShare(col: ColumnProfile, targetKey: string): number {
  for (const entry of col.stats.topK ?? []) {
    if (sentinelKey(entry.value) === targetKey) {
      return entry.pct;
    }
  }
  return 0;
}

/**
 * Pure-TypeScript drift comparator over two `DataFrameProfile` JSON snapshots.
 * Defaults to `"warn"` severity and supports configurable sentinel lists for
 * detecting sentinel flooding, schema changes, join fan-outs, and null/cardinality drift.
 *
 * Works deterministically without loading the native Rust FFI binary.
 */
export function diffProfile(
  baseline: DataFrameProfile,
  current: DataFrameProfile,
  tolerances?: ProfileDriftTolerances,
): ProfileDiffReport {
  const severity = tolerances?.severity ?? "warn";
  const findings: ProfileDriftFinding[] = [];

  // 1. Row-count drift (e.g. join fan-out or truncated ingest)
  if (tolerances?.maxRowCountDeltaPct !== undefined) {
    const baseRows = baseline.metadata.totalRows;
    const currRows = current.metadata.totalRows;
    const relDelta =
      baseRows === 0 ? (currRows === 0 ? 0 : 1) : Math.abs(currRows - baseRows) / baseRows;
    if (relDelta > tolerances.maxRowCountDeltaPct) {
      findings.push({
        severity,
        kind: "row_count_drift",
        message: `Row count changed from ${baseRows} to ${currRows} (${(relDelta * 100).toFixed(1)}% delta > ${(tolerances.maxRowCountDeltaPct * 100).toFixed(1)}% tolerance)`,
        baseline: baseRows,
        current: currRows,
      });
    }
  }

  const baseCols = new Map(baseline.columns.map((c) => [c.name, c]));
  const currCols = new Map(current.columns.map((c) => [c.name, c]));

  // 2. Schema drift: missing & added columns
  for (const [name, bCol] of baseCols) {
    if (!currCols.has(name)) {
      findings.push({
        severity,
        kind: "schema_missing_column",
        column: name,
        message: `Column "${name}" (${bCol.dtype}) present in baseline is missing in current profile`,
        baseline: bCol.dtype,
        current: null,
      });
    }
  }
  for (const [name, cCol] of currCols) {
    if (!baseCols.has(name)) {
      findings.push({
        severity,
        kind: "schema_added_column",
        column: name,
        message: `Column "${name}" (${cCol.dtype}) was added in current profile`,
        baseline: null,
        current: cCol.dtype,
      });
    }
  }

  const sentinels = tolerances?.sentinels ?? [];
  const maxSentinelPctDelta = tolerances?.maxSentinelPctDelta ?? 0.05;

  // 3. Per-column dtype, null rate, uniqueness, and sentinel flooding checks
  for (const [name, bCol] of baseCols) {
    const cCol = currCols.get(name);
    if (!cCol) continue;

    if (bCol.dtype !== cCol.dtype) {
      findings.push({
        severity,
        kind: "dtype_changed",
        column: name,
        message: `Column "${name}" dtype changed from "${bCol.dtype}" to "${cCol.dtype}"`,
        baseline: bCol.dtype,
        current: cCol.dtype,
      });
    }

    if (tolerances?.maxNullPctDelta !== undefined) {
      const nullDelta = cCol.stats.nullPct - bCol.stats.nullPct;
      if (nullDelta > tolerances.maxNullPctDelta) {
        findings.push({
          severity,
          kind: "null_rate_drift",
          column: name,
          message: `Column "${name}" null rate jumped from ${(bCol.stats.nullPct * 100).toFixed(2)}% to ${(cCol.stats.nullPct * 100).toFixed(2)}% (+${(nullDelta * 100).toFixed(2)}pp)`,
          baseline: bCol.stats.nullPct,
          current: cCol.stats.nullPct,
        });
      }
    }

    if (
      tolerances?.maxUniquenessDelta !== undefined &&
      bCol.stats.uniquenessRatio !== undefined &&
      cCol.stats.uniquenessRatio !== undefined
    ) {
      const uniqDelta = Math.abs(cCol.stats.uniquenessRatio - bCol.stats.uniquenessRatio);
      if (uniqDelta > tolerances.maxUniquenessDelta) {
        findings.push({
          severity,
          kind: "uniqueness_drift",
          column: name,
          message: `Column "${name}" uniquenessRatio shifted from ${bCol.stats.uniquenessRatio.toFixed(4)} to ${cCol.stats.uniquenessRatio.toFixed(4)}`,
          baseline: bCol.stats.uniquenessRatio,
          current: cCol.stats.uniquenessRatio,
        });
      }
    }

    for (const sentinel of sentinels) {
      const key = sentinelKey(sentinel);
      const baseShare = findTopKShare(bCol, key);
      const currShare = findTopKShare(cCol, key);
      const delta = currShare - baseShare;
      if (delta > maxSentinelPctDelta) {
        findings.push({
          severity,
          kind: "sentinel_flooding",
          column: name,
          message: `Column "${name}" sentinel ${JSON.stringify(sentinel)} share rose from ${(baseShare * 100).toFixed(1)}% to ${(currShare * 100).toFixed(1)}%`,
          baseline: baseShare,
          current: currShare,
        });
      }
    }
  }

  return {
    drifted: findings.length > 0,
    severity,
    findings,
  };
}
