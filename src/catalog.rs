use crate::{disk, graph, native, registry::Apps, scan};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

pub fn programs(reg: &Apps) -> Vec<Value> {
    let mut seen = BTreeSet::new();
    reg.items
        .iter()
        .filter_map(|(name, path, src)| {
            if !seen.insert((name.to_lowercase(), disk::key(path)))
                || !disk::plain(path).is_ok_and(|m| m.is_dir())
            {
                return None;
            }
            Some(json!({"name":name,"root":path,"via":src}))
        })
        .collect()
}
pub fn select(entries: &[Value], query: &str) -> Result<PathBuf, String> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Err("请输入应用名或编号".into());
    }
    let matches: Vec<_> = entries
        .iter()
        .enumerate()
        .filter(|(i, item)| match q.parse::<usize>() {
            Ok(n) => i + 1 == n,
            Err(_) => item["name"].as_str().unwrap().to_lowercase().contains(&q),
        })
        .collect();
    let pick = if let [(_, item)] = matches.as_slice() {
        Some(*item)
    } else {
        let mut exact = matches
            .iter()
            .filter(|(_, i)| i["name"].as_str().unwrap().to_lowercase() == q);
        match (exact.next(), exact.next()) {
            (Some((_, item)), None) => Some(*item),
            _ => None,
        }
    };
    if let Some(v) = pick {
        return Ok(v["root"].as_str().unwrap().into());
    }
    if matches.is_empty() {
        return Err("没有可定位的同名应用。也可以输入主程序或安装目录的路径。".into());
    }
    let mut msg = "找到多个应用，请用编号选择".to_owned();
    for (i, m) in matches.iter().take(20) {
        msg.push_str(&format!(
            "\n  {}  {}  {}",
            i + 1,
            m["name"].as_str().unwrap(),
            m["root"].as_str().unwrap()
        ))
    }
    Err(msg)
}

// Only known non-reparse, immediate program files. The inventory never executes them.
pub fn components(root: &Path) -> Value {
    let mut found = vec![];
    let mut errors = 0;
    if let Ok(ls) = fs::read_dir(root) {
        for entry in ls {
            let Ok(entry) = entry else {
                errors += 1;
                continue;
            };
            let p = entry.path();
            let Some(ext) = p.extension().and_then(|s| s.to_str()) else {
                continue;
            };
            if !matches!(ext.to_ascii_lowercase().as_str(), "exe" | "dll") {
                continue;
            }
            if !entry
                .metadata()
                .is_ok_and(|m| m.is_file() && !disk::remote_or_link(&m))
            {
                errors += 1;
                continue;
            }
            found.push((!ext.eq_ignore_ascii_case("exe"), p))
        }
    } else {
        errors += 1
    }
    found.sort();
    let total = found.len();
    let mut items = vec![];
    for (_, file) in found.into_iter().take(48) {
        let Some(table) = native::inspect(&file) else {
            errors += 1;
            continue;
        };
        if table.get("error").is_some() {
            errors += 1
        }
        items.push(json!({"file":file.file_name().unwrap().to_string_lossy(),"description":crate::version::description(&file),"imports":table}))
    }
    json!({"total":total,"errors":errors,"items":items})
}

// Each top-level folder is inventoried once. The same facts serve as evidence
// when evaluating another folder. Never sum per-folder estimates into a promise.
pub fn workspace(root: &Path, reg: &Apps, fast: bool, agents: bool) -> Result<Value, String> {
    let mut dirs = vec![];
    let mut skipped = 0;
    let mut loose_files = 0;
    let mut loose_bytes = 0u64;
    for it in fs::read_dir(root).map_err(|e| e.to_string())? {
        let Ok(item) = it else {
            skipped += 1;
            continue;
        };
        let Ok(md) = item.metadata() else {
            skipped += 1;
            continue;
        };
        if disk::remote_or_link(&md) {
            skipped += 1;
            continue;
        }
        if md.is_dir() {
            dirs.push(item.path())
        } else if md.is_file() {
            loose_files += 1;
            loose_bytes += md.len()
        }
    }
    dirs.sort();
    let all: Vec<_> = dirs
        .into_iter()
        .map(|p| scan::scan(p, fast, false))
        .collect();
    let index = graph::Index::build(&all);
    let reports: Vec<_> = all
        .iter()
        .enumerate()
        .map(|(i, f)| graph::preview(f, &index, Some(i), reg, fast, agents))
        .collect();
    Ok(
        json!({"mode":"workspace","root":root,"reports":reports,"project_edges":index.edges(),"fast":fast,"registry_skips":reg.failures,
        "workspace_skips":skipped,"loose_files":loose_files,"loose_bytes":loose_bytes}),
    )
}
