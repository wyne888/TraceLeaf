// Membership is evidence from a local manifest, not cryptographic proof.
use crate::disk;
use serde_json::{Value, json};
use std::{fs, path::Path};

fn record_path(s: &str) -> Option<&str> {
    if let Some(q) = s.strip_prefix('"') {
        let (name, _) = q.split_once("\",")?;
        if name.contains('"') { None } else { Some(name) }
    } else {
        s.split_once(',').map(|(p, _)| p)
    }
}
fn exact_entry(base: &Path, relative: &str, target_key: &str) -> bool {
    !Path::new(relative).is_absolute()
        && disk::normalize(base, relative).is_some_and(|full| {
            disk::key(&full) == target_key && Path::new(target_key).starts_with(disk::key(base))
        })
}

pub fn manifests(path: &Path) -> (Vec<Value>, u64) {
    let mut evidence = Vec::new();
    let mut skipped = 0;
    let key = disk::key(path);
    for dir in path.ancestors().skip(1).filter(|p| p.parent().is_some()) {
        for file in [
            dir.join("install-manifest.json"),
            dir.join(r"resources\install-manifest.json"),
        ] {
            if !disk::plain(&file).is_ok_and(|m| m.is_file()) {
                continue;
            }
            let Some(j) = disk::read_small(&file)
                .ok()
                .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            else {
                skipped += 1;
                continue;
            };
            if j["files"].as_array().is_some_and(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .any(|s| exact_entry(dir, s, &key))
            }) {
                let v = j["appVersion"]
                    .as_str()
                    .filter(|x| crate::rules::valid_name(x));
                evidence
                    .push(json!({"kind":"安装清单逐项匹配","source":file,"version":v,"base":dir}))
            }
        }
        if !dir
            .file_name()
            .is_some_and(|x| x.eq_ignore_ascii_case("site-packages"))
        {
            continue;
        }
        let Ok(ls) = fs::read_dir(dir) else {
            skipped += 1;
            continue;
        };
        for e in ls.flatten() {
            let package = e.path();
            if !package
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("dist-info"))
            {
                continue;
            }
            let record = package.join("RECORD");
            if disk::plain(&record).is_err() {
                skipped += 1;
                continue;
            }
            let Ok(data) = disk::read_small(&record) else {
                skipped += 1;
                continue;
            };
            if data
                .lines()
                .filter_map(record_path)
                .any(|p| exact_entry(dir, p, &key))
            {
                evidence.push(json!({"kind":"Python 安装清单匹配","source":record,"base":dir}))
            }
        }
    }
    (evidence, skipped)
}
