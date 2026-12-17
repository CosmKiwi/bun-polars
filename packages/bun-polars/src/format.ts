import type { FormatTableOptions, SchemaField, ToRowsOptions } from "./types.js";

export interface FormattableDataFrame {
  readonly disposed: boolean;
  readonly height: number;
  readonly schemaFields: SchemaField[];
  toRows(opts?: ToRowsOptions): Record<string, unknown>[];
}

function shortDType(dtype: string): string {
  switch (dtype) {
    case "Int8":
      return "i8";
    case "Int16":
      return "i16";
    case "Int32":
      return "i32";
    case "Int64":
      return "i64";
    case "UInt8":
      return "u8";
    case "UInt16":
      return "u16";
    case "UInt32":
      return "u32";
    case "UInt64":
      return "u64";
    case "Float32":
      return "f32";
    case "Float64":
      return "f64";
    case "Boolean":
      return "bool";
    case "String":
      return "str";
    case "Binary":
      return "binary";
    default:
      return dtype.toLowerCase();
  }
}

function truncateUtf8(str: string, maxWidth: number): string {
  // Replace control newlines/tabs so multi-line strings don't break table borders
  const singleLine = str.replace(/\r?\n/g, "↵").replace(/\t/g, " ");
  if (singleLine.length <= maxWidth) return singleLine;
  const chars = Array.from(singleLine);
  if (chars.length <= maxWidth) return singleLine;
  return `${chars.slice(0, Math.max(1, maxWidth - 1)).join("")}…`;
}

function formatCellValue(value: unknown, maxWidth: number): string {
  if (value === null || value === undefined) return "null";
  if (typeof value === "string") return truncateUtf8(value, maxWidth);
  if (typeof value === "number" || typeof value === "boolean" || typeof value === "bigint") {
    return truncateUtf8(String(value), maxWidth);
  }
  if (value instanceof Uint8Array) {
    return truncateUtf8(`<Binary ${value.byteLength} bytes>`, maxWidth);
  }
  try {
    return truncateUtf8(JSON.stringify(value), maxWidth);
  } catch {
    return truncateUtf8(String(value), maxWidth);
  }
}

function padCell(str: string, width: number): string {
  const len = Array.from(str).length;
  return len >= width ? str : str + " ".repeat(width - len);
}

/**
 * Formats a `DataFrame` as a Polars-style aligned ASCII/Unicode table without
 * materializing the full table (slices head/tail rows on demand).
 */
export function formatDataFrameTable(
  df: FormattableDataFrame,
  opts?: FormatTableOptions,
): string {
  if (df.disposed) {
    return "DataFrame [disposed]";
  }

  const maxRows = Math.max(1, opts?.maxRows ?? 10);
  const maxCols = Math.max(2, opts?.maxCols ?? 12);
  const maxColWidth = Math.max(4, opts?.maxColWidth ?? 32);

  const height = df.height;
  const allFields = df.schemaFields;
  const width = allFields.length;
  const headerLine = `shape: (${height.toLocaleString("en-US")}, ${width})`;

  if (width === 0) {
    return `${headerLine}\n┌┐\n╞╡\n└┘`;
  }

  // Select displayed columns (with optional ellipsis column)
  type DisplayCol = { kind: "field"; field: SchemaField } | { kind: "ellipsis" };
  const displayCols: DisplayCol[] = [];
  if (width <= maxCols) {
    for (const field of allFields) displayCols.push({ kind: "field", field });
  } else {
    const leftCount = Math.ceil(maxCols / 2);
    const rightCount = Math.floor(maxCols / 2);
    for (let i = 0; i < leftCount; i++) displayCols.push({ kind: "field", field: allFields[i] });
    displayCols.push({ kind: "ellipsis" });
    for (let i = width - rightCount; i < width; i++) {
      displayCols.push({ kind: "field", field: allFields[i] });
    }
  }

  // Slice only head (+ optional tail) rows — never materialize the full DataFrame
  type DisplayRow = { kind: "data"; row: Record<string, unknown> } | { kind: "ellipsis" };
  const displayRows: DisplayRow[] = [];
  if (height <= maxRows) {
    const rows = height > 0 ? df.toRows({ offset: 0, limit: height, jsonSafe: true }) : [];
    for (const row of rows) displayRows.push({ kind: "data", row });
  } else {
    const headCount = Math.ceil(maxRows / 2);
    const tailCount = Math.floor(maxRows / 2);
    const headRows = df.toRows({ offset: 0, limit: headCount, jsonSafe: true });
    for (const row of headRows) displayRows.push({ kind: "data", row });
    displayRows.push({ kind: "ellipsis" });
    if (tailCount > 0) {
      const tailRows = df.toRows({ offset: height - tailCount, limit: tailCount, jsonSafe: true });
      for (const row of tailRows) displayRows.push({ kind: "data", row });
    }
  }

  // Build formatted grid & compute column widths
  const names = displayCols.map((c) =>
    c.kind === "ellipsis" ? "…" : truncateUtf8(c.field.name, maxColWidth),
  );
  const dtypes = displayCols.map((c) =>
    c.kind === "ellipsis" ? "…" : truncateUtf8(shortDType(c.field.dtype), maxColWidth),
  );
  const body: string[][] = displayRows.map((r) => {
    if (r.kind === "ellipsis") {
      return displayCols.map(() => "…");
    }
    return displayCols.map((c) =>
      c.kind === "ellipsis" ? "…" : formatCellValue(r.row[c.field.name], maxColWidth),
    );
  });

  const colWidths = displayCols.map((_, cIdx) => {
    let w = Math.max(3, Array.from(names[cIdx]).length, Array.from(dtypes[cIdx]).length);
    for (const row of body) {
      const cellLen = Array.from(row[cIdx]).length;
      if (cellLen > w) w = cellLen;
    }
    return w;
  });

  const topBorder = `┌${colWidths.map((w) => "─".repeat(w + 2)).join("┬")}┐`;
  const midBorder = `╞${colWidths.map((w) => "═".repeat(w + 2)).join("╪")}╡`;
  const botBorder = `└${colWidths.map((w) => "─".repeat(w + 2)).join("┴")}┘`;

  const formatLine = (cells: string[]) =>
    `│ ${cells.map((cell, i) => padCell(cell, colWidths[i])).join(" ┆ ")} │`;

  const lines = [
    headerLine,
    topBorder,
    formatLine(names),
    formatLine(colWidths.map(() => "---")),
    formatLine(dtypes),
    midBorder,
    ...body.map(formatLine),
    botBorder,
  ];
  return lines.join("\n");
}
