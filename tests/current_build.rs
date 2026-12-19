// Regression checks on this build and this repository. No test project is created.
use serde_json::Value;
use std::{fs, path::Path, process::Command};
const EXE: &str = env!("CARGO_BIN_EXE_traceleaf");
const ROOT: &str = env!("CARGO_MANIFEST_DIR");
fn report(args: &[&str]) -> Value {
    let result = Command::new(EXE).args(args).output().unwrap();
    assert!(result.status.success(), "{:?}", result);
    serde_json::from_slice(&result.stdout).unwrap()
}

#[test]
fn actual_binary_imports_and_summary() {
    let full = report(&["file", EXE, "--json"]);
    let brief = report(&["file", EXE, "--summary"]);
    let deps = full["native"]["direct"].as_array().unwrap();
    assert!(deps.iter().any(|x| x == "kernel32.dll"));
    assert_eq!(full["path_bytes"], fs::metadata(EXE).unwrap().len());
    assert_eq!(brief["native"]["direct_count"], deps.len());
    assert_eq!(brief["path_bytes"], full["path_bytes"]);
}
#[test]
fn rust_source_project_owner() {
    let source = Path::new(ROOT).join("src/main.rs");
    let r = report(&["file", source.to_str().unwrap(), "--json"]);
    assert_eq!(r["project"], ROOT);
    assert_eq!(r["path_bytes"], fs::metadata(source).unwrap().len());
}
#[test]
fn two_scans_of_real_source_agree() {
    let src = Path::new(ROOT).join("src");
    let s = src.to_str().unwrap();
    let a = report(&["project", s, "--json"]);
    let b = report(&["project", s, "--fast", "--summary"]);
    let files = fs::read_dir(src)
        .unwrap()
        .filter_map(Result::ok)
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .collect::<Vec<_>>();
    assert_eq!(a["space"]["files"], files.len());
    assert_eq!(a["space"]["path_bytes"], files.iter().sum::<u64>());
    assert_eq!(a["space"]["path_bytes"], b["space"]["path_bytes"]);
    assert!(b["space"].get("all_paths_removed_estimate").is_none());
    assert_eq!(a["space"]["unmeasured_files"], 0);
}
