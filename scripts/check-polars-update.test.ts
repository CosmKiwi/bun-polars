import { describe, expect, test } from "bun:test";
import {
  isGitSha,
  parseCurrentPolarsSpec,
  planCargoTomlUpdate,
  updateReadmePolarsBadge,
} from "./check-polars-update";

const SAMPLE_CARGO_TOML = `[workspace.dependencies]
polars = { version = "0.55", default-features = false, features = [
    "lazy",
    "sql",
] }
`;

describe("check-polars-update", () => {
  test("parses current crates.io version spec", () => {
    expect(parseCurrentPolarsSpec(SAMPLE_CARGO_TOML)).toBe('version = "0.55"');
  });

  test("plans crates.io version bump", () => {
    const plan = planCargoTomlUpdate(SAMPLE_CARGO_TOML, {
      kind: "crates-io",
      value: "0.56.0",
    });

    expect(plan.needsUpdate).toBe(true);
    expect(plan.branchName).toBe("chore/polars-0.56.0");
    expect(plan.updatedCargoToml).toContain(
      'polars = { version = "0.56.0", default-features = false',
    );
  });

  test("plans pola-rs/polars git tag bump and can switch back to crates.io", () => {
    const tagPlan = planCargoTomlUpdate(SAMPLE_CARGO_TOML, {
      kind: "git-tag",
      value: "py-2.2.0",
    });

    expect(tagPlan.needsUpdate).toBe(true);
    expect(tagPlan.branchName).toBe("chore/polars-py-2.2.0");
    expect(tagPlan.updatedCargoToml).toContain(
      'polars = { git = "https://github.com/pola-rs/polars.git", tag = "py-2.2.0", default-features = false',
    );

    const backToCrates = planCargoTomlUpdate(tagPlan.updatedCargoToml, {
      kind: "crates-io",
      value: "0.57.0",
    });
    expect(backToCrates.needsUpdate).toBe(true);
    expect(backToCrates.updatedCargoToml).toContain(
      'polars = { version = "0.57.0", default-features = false',
    );
  });

  test("reports no update when spec already matches", () => {
    const plan = planCargoTomlUpdate(SAMPLE_CARGO_TOML, {
      kind: "crates-io",
      value: "0.55",
    });
    expect(plan.needsUpdate).toBe(false);
  });

  test("distinguishes git commit SHAs from release tags", () => {
    expect(isGitSha("a1b2c3d")).toBe(true);
    expect(isGitSha("py-2.2.0")).toBe(false);
    expect(isGitSha("rs-0.56.0")).toBe(false);
  });

  test("updates README Polars badge for both versions and hyphenated git tags", () => {
    const sample = "[![Rust Polars](https://img.shields.io/badge/Rust%20Polars-0.55-24292e?logo=polars)](./Cargo.toml)";
    expect(updateReadmePolarsBadge(sample, "0.56.0")).toContain("Rust%20Polars-0.56.0-24292e");
    expect(updateReadmePolarsBadge(sample, "py-2.2.0")).toContain("Rust%20Polars-py--2.2.0-24292e");
  });
});
