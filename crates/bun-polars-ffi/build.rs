use std::fs;
use std::path::PathBuf;

fn main() {
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default());
    let workspace_root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .map(PathBuf::from)
        .unwrap_or(manifest_dir);

    let lock_path = workspace_root.join("Cargo.lock");
    println!("cargo:rerun-if-changed={}", lock_path.display());

    let version = extract_polars_version(&lock_path).unwrap_or_else(|| "unknown".to_string());
    println!("cargo:rustc-env=BP_POLARS_VERSION={version}");
}

fn extract_polars_version(lock_path: &PathBuf) -> Option<String> {
    let content = fs::read_to_string(lock_path).ok()?;
    let mut in_polars_pkg = false;
    let mut version: Option<String> = None;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed == "[[package]]" {
            if in_polars_pkg && version.is_some() {
                return version;
            }
            in_polars_pkg = false;
        } else if trimmed == r#"name = "polars""# {
            in_polars_pkg = true;
        } else if in_polars_pkg {
            if let Some(rest) = trimmed.strip_prefix("version = \"")
                && let Some(ver) = rest.strip_suffix('"')
            {
                version = Some(ver.to_string());
            } else if let Some(rest) = trimmed.strip_prefix("source = \"git+")
                && let Some(tag_part) = rest.split("?tag=").nth(1)
                && let Some(tag) = tag_part.split('#').next()
            {
                return Some(tag.to_string());
            }
        }
    }
    version
}
