use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use toml_edit::DocumentMut;

fn main() {
    // Re-run if any of the candidate sources change.
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-env-changed=DETAXINE_UI_VERSION");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());

    let workspace_toml = find_workspace_manifest(&manifest_dir);
    if let Some(ref p) = workspace_toml {
        println!("cargo:rerun-if-changed={}", p.display());
    }

    let version = env::var("DETAXINE_UI_VERSION")
        .ok()
        // (1) CI override — makes failures loud and explicit
        .or_else(|| {
            workspace_toml
                .as_ref()
                .and_then(|p| read_workspace_dep_version(p))
        })
        // (2) dev / CI: workspace.dependencies.detaxine-ui.version
        .or_else(|| read_own_dep_version(&manifest_dir.join("Cargo.toml")))
        // (3) published crate: cargo rewrites `workspace = true` to a concrete version
        .expect(
            "could not determine detaxine-ui version. \
             Set DETAXINE_UI_VERSION, or ensure the CLI's Cargo.toml declares \
             `detaxine-ui` (explicit version or workspace = true).",
        );

    println!("cargo:rustc-env=DETAXINE_UI_VERSION={version}");
}

fn find_workspace_manifest(start: &Path) -> Option<PathBuf> {
    let mut dir = start.to_path_buf();
    while dir.pop() {
        let candidate = dir.join("Cargo.toml");
        if candidate.exists() {
            if let Ok(c) = fs::read_to_string(&candidate) {
                if c.contains("[workspace]") {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

fn read_workspace_dep_version(workspace_toml: &Path) -> Option<String> {
    let doc: DocumentMut = fs::read_to_string(workspace_toml).ok()?.parse().ok()?;
    doc.get("workspace")?
        .get("dependencies")?
        .get("detaxine-ui")?
        .get("version")?
        .as_str()
        .map(str::to_owned)
}

fn read_own_dep_version(cli_manifest: &Path) -> Option<String> {
    let doc: DocumentMut = fs::read_to_string(cli_manifest).ok()?.parse().ok()?;

    for section in ["dependencies", "dev-dependencies", "build-dependencies"] {
        let Some(dep) = doc.get(section).and_then(|d| d.get("detaxine-ui")) else {
            continue;
        };
        if let Some(v) = dep.get("version").and_then(|v| v.as_str()) {
            return Some(strip_caret(v));
        }
        if let Some(v) = dep.as_str() {
            return Some(strip_caret(v));
        }
    }
    None
}

fn strip_caret(v: &str) -> String {
    v.trim_start_matches(['^', '=', ' ', '>', '<']).to_string()
}
