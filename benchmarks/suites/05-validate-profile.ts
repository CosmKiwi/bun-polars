import { join } from "node:path";
import { DataFrame, liveHandleCount } from "../../packages/bun-polars/src/index";
import { DATA_DIR, timeBench, type BenchResult } from "./common";

const lineitemPath = join(DATA_DIR, "lineitem.parquet");
const COLS = ["l_orderkey", "l_quantity", "l_extendedprice", "l_returnflag", "l_linestatus"];

/**
 * Data Validation & Profiling benchmarks (`V1`–`V2`) over 6M-row TPC-H `lineitem.parquet`:
 *   - V1: `df.validate()` structural + numeric bounds + allowedValues (exercises `topK: 0` fast path)
 *   - V2: `df.profile()` full single-pass Rust profiling (min/max, nulls, entropy, top-K)
 */
export function runValidateProfileSuite(): BenchResult[] {
  const results: BenchResult[] = [];
  const baselineHandles = liveHandleCount();

  // Pre-load once so timings isolate validate() / profile() rather than Parquet I/O
  using df = DataFrame.readParquet(lineitemPath, { columns: COLS });

  results.push(
    timeBench(
      "validate",
      "V1: Validate 6M lineitem (structural + bounds)",
      "bun-polars (validate)",
      () => {
        const report = df.validate({
          name: "tpch-lineitem-contract",
          minRows: 5_000_000,
          maxRows: 7_000_000,
          columns: [
            { column: "l_orderkey", nullable: false, min: 1 },
            { column: "l_quantity", nullable: false, noNaN: true, noInf: true, min: 1, max: 50 },
            { column: "l_extendedprice", nullable: false, noNaN: true, noInf: true, min: 0 },
            { column: "l_returnflag", dtype: "String", nullable: false, allowedValues: ["A", "N", "R"] },
            { column: "l_linestatus", dtype: "String", nullable: false, allowedValues: ["F", "O"] },
          ],
        });
        if (!report.valid) {
          const failed = report.checks.filter((c) => !c.passed);
          throw new Error(`V1 contract failed unexpectedly: ${JSON.stringify(failed)}`);
        }
        return { rows: report.rowCount, checksum: report.checks.length };
      },
    ),
  );

  results.push(
    timeBench(
      "validate",
      "V2: Profile 6M lineitem (full stats + topK)",
      "bun-polars (profile)",
      () => {
        const prof = df.profile({ topK: 10 });
        return { rows: prof.metadata.totalRows, checksum: prof.columns.length };
      },
    ),
  );

  if (liveHandleCount() !== baselineHandles + 1) {
    throw new Error(
      `Handle leak in 05-validate-profile: expected ${baselineHandles + 1}, got ${liveHandleCount()}`,
    );
  }

  return results;
}

if (import.meta.main) {
  console.log(JSON.stringify(runValidateProfileSuite(), null, 2));
}
