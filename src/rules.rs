use crate::{disk, scan::Facts};
use serde_json::Value;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub fn relevant(n: &str) -> bool {
    matches!(
        n,
        "package.json"
            | "cargo.toml"
            | "platformio.ini"
            | "docker-compose.yml"
            | "docker-compose.yaml"
            | "compose.yml"
            | "compose.yaml"
            | "cmakelists.txt"
            | "local.properties"
            | ".git"
            | "pyproject.toml"
            | "requirements.txt"
            | "go.mod"
    ) || [".ps1", ".bat", ".cmd", ".sh", ".cmake"]
        .iter()
        .any(|ext| n.ends_with(ext))
}
fn optional(file: &Path, f: &mut Facts) -> Option<String> {
    match disk::plain(file) {
        Ok(m) if m.is_file() => match disk::read_small(file) {
            Ok(t) => Some(t),
            Err(e) => {
                f.warn(file, &e.to_string());
                None
            }
        },
        Err(e) if e.kind() != io::ErrorKind::NotFound => {
            f.warn(file, "跳过链接或不可读清单");
            None
        }
        _ => None,
    }
}
pub fn worktrees(git: &Path, f: &mut Facts) {
    let w = git.join("worktrees");
    if !disk::plain(&w).is_ok_and(|m| m.is_dir()) {
        return;
    }
    let Ok(it) = fs::read_dir(&w) else {
        f.warn(&w, "工作树记录不可读");
        return;
    };
    for e in it.flatten().take(512) {
        let p = e.path().join("gitdir");
        if let Some(s) = optional(&p, f)
            && let Some(target) = disk::normalize(git, s.trim())
            && target.file_name().is_some_and(|v| v == ".git")
            && let Some(parent) = target.parent()
        {
            f.reference(&p, 1, "Git 工作树", parent.to_owned());
        }
    }
}
pub fn pnpm(nm: &Path, f: &mut Facts) {
    let file = nm.join(".modules.yaml");
    let Some(text) = optional(&file, f) else {
        return;
    };
    for (i, line) in text.lines().enumerate() {
        if let Some(raw) = line.strip_prefix("storeDir:")
            && let Some(p) = disk::normalize(nm, raw)
        {
            f.reference(&file, i + 1, "pnpm 公共仓库", p)
        }
        if let Some(raw) = line.strip_prefix("virtualStoreDir:")
            && let Some(p) = disk::normalize(nm, raw)
            && p.ends_with(r"node_modules\.pnpm")
            && let Some(top) = p.parent().and_then(Path::parent)
            && !inside(top, &f.root)
            && top.parent().is_some()
        {
            f.reference(&file, i + 1, "疑似原项目位置", top.to_owned())
        }
    }
}
pub fn venv(dir: &Path, f: &mut Facts) {
    let file = dir.join("pyvenv.cfg");
    let Some(t) = optional(&file, f) else { return };
    for (i, line) in t.lines().enumerate() {
        if let Some((k, v)) = line.split_once('=')
            && k.trim() == "home"
            && let Some(p) = disk::normalize(dir, v)
        {
            f.reference(&file, i + 1, "Python 基础环境", p);
        }
    }
}
pub fn inside(p: &Path, root: &Path) -> bool {
    Path::new(&disk::key(p)).starts_with(disk::key(root))
}
pub fn valid_name(n: &str) -> bool {
    !n.is_empty()
        && n.len() < 200
        && n.chars()
            .all(|c| c.is_alphanumeric() || "@.-_/+".contains(c))
}
pub fn package_name(path: &Path) -> Option<String> {
    let json: Value = serde_json::from_str(&disk::read_small(path).ok()?).ok()?;
    json.get("name")?
        .as_str()
        .filter(|s| valid_name(s))
        .map(str::to_owned)
}
fn npm(path: &Path, text: &str, f: &mut Facts) {
    let Ok(j) = serde_json::from_str::<Value>(text) else {
        f.warn(path, "JSON 无法解析");
        return;
    };
    if let Some(n) = j["name"].as_str().filter(|s| valid_name(s)) {
        f.packages.push((n.to_owned(), path.to_owned()))
    }
    for key in [
        "dependencies",
        "devDependencies",
        "optionalDependencies",
        "peerDependencies",
    ] {
        let Some(map) = j[key].as_object() else {
            continue;
        };
        for (name, version) in map {
            if !valid_name(name) {
                continue;
            }
            let Some(spec) = version.as_str() else {
                continue;
            };
            if let Some(raw) = spec
                .strip_prefix("file:")
                .or_else(|| spec.strip_prefix("link:"))
                .or_else(|| spec.starts_with('.').then_some(spec))
            {
                if let Some(target) = disk::normalize(path.parent().unwrap(), raw) {
                    f.reference(path, 0, "本地包", target)
                }
            } else {
                f.needs.push((
                    name.clone(),
                    path.to_owned(),
                    spec.starts_with("workspace:"),
                ))
            }
        }
    }
    if let Some(scripts) = j["scripts"].as_object() {
        for v in scripts.values().filter_map(Value::as_str) {
            script(path, v, 0, f)
        }
    }
}
fn ident(s: &str) -> bool {
    !s.is_empty()
        && s.len() < 128
        && s.chars()
            .all(|x| x.is_ascii_alphanumeric() || x == '_' || x == '-' || x == '.')
}

// Match literal local paths only, without shell execution or environment expansion.
fn absolute_literals(s: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i + 3 < b.len() {
        let prev = if i == 0 { b' ' } else { b[i - 1] };
        let win =
            b[i].is_ascii_alphabetic() && b[i + 1] == b':' && matches!(b[i + 2], b'/' | b'\\');
        let bash = b[i] == b'/' && b[i + 1].is_ascii_alphabetic() && b[i + 2] == b'/';
        if !(win || bash) || !(b" \t'\"=({[,;".contains(&prev) || i >= 2 && &b[i - 2..i] == b":-") {
            i += 1;
            continue;
        }
        let quote = matches!(prev, b'"' | b'\'');
        let mut j = i + 3;
        while j < b.len() {
            let x = b[j];
            if (quote && x == prev)
                || (!quote && (x.is_ascii_whitespace() || b"\"'\x60|<>,;)}]".contains(&x)))
            {
                break;
            }
            j += 1;
        }
        let token = &s[i..j];
        if token.len() <= 1024
            && !token.contains(['$', '%', '*', '?', '!', '\x60', '\r', '\n'])
            && !token[3..].contains(':')
            && (!bash || token.len() > 3)
        {
            let norm = if bash {
                format!(
                    "{}:/{}",
                    (b[i + 1] as char).to_ascii_uppercase(),
                    &token[3..]
                )
            } else {
                token.to_owned()
            };
            if let Some(p) = disk::normalize(Path::new(""), &norm)
                && p.parent().is_some()
            {
                out.push(p)
            }
        }
        i = j + 1;
    }
    out
}
fn script(file: &Path, line: &str, i: usize, f: &mut Facts) {
    let s = line.trim_start();
    if s.is_empty()
        || s.starts_with(['#', ';'])
        || s.starts_with("//")
        || s.starts_with("::")
        || s.get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("rem "))
    {
        return;
    }
    let lower = s.to_ascii_lowercase();
    if [
        "password",
        "passwd",
        "secret",
        "token",
        "private_key",
        "api_key",
        "apikey",
        "connectionstring",
    ]
    .iter()
    .any(|x| lower.contains(x))
    {
        return;
    }
    // cmd.exe quotes the entire assignment in set "KEY=value with spaces".
    let assignment = if file
        .extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| x.eq_ignore_ascii_case("bat") || x.eq_ignore_ascii_case("cmd"))
    {
        let cmd = s.trim_start_matches('@');
        cmd.get(..4)
            .filter(|prefix| prefix.eq_ignore_ascii_case("set "))
            .and_then(|_| cmd[4..].trim().strip_prefix('"'))
            .and_then(|a| a.split_once('='))
            .and_then(|(_, v)| v.split_once('"'))
            .map(|(v, _)| format!("\"{v}\""))
    } else {
        None
    };
    for p in absolute_literals(assignment.as_deref().unwrap_or(s)) {
        let kind = match p
            .extension()
            .and_then(|x| x.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "txt" | "pdf" | "md" | "docx" | "pptx" | "xlsx" | "csv" | "jpg" | "png" | "psd"
            | "blend" | "key" | "pem" => "外部文档或个人数据",
            _ => "脚本路径",
        };
        f.reference(file, i, kind, p)
    }
}

fn path_setting(path: &Path, i: usize, value: &str, kind: &'static str, f: &mut Facts) {
    if value.is_empty() || value.contains(['$', '%', '{', '}']) || value.contains("://") {
        return;
    }
    if let Some(p) = disk::normalize(path.parent().unwrap(), value) {
        f.reference(path, i, kind, p)
    }
}
fn toml_path(line: &str) -> Option<&str> {
    for (i, _) in line.match_indices("path") {
        if i > 0 && !line[..i].ends_with([' ', '\t', '{', ',']) {
            continue;
        }
        let Some(val) = line[i + 4..].trim_start().strip_prefix('=') else {
            continue;
        };
        let val = val.trim_start();
        if val.starts_with(['\'', '"']) {
            return val[1..].split(val.chars().next()?).next();
        }
    }
    None
}
pub fn parse(path: &Path, name: &str, f: &mut Facts) {
    let text = match disk::read_small(path) {
        Ok(t) => t,
        Err(e) => {
            f.warn(path, &e.to_string());
            return;
        }
    };
    if name == "package.json" {
        return npm(path, &text, f);
    }
    let mut volume_indent = None;
    let mut block_comment = false;
    for (idx, raw) in text.lines().enumerate() {
        let line = raw.trim();
        let i = idx + 1;
        if name.ends_with(".ps1") && (block_comment || line.starts_with("<#")) {
            block_comment = !line.contains("#>");
            continue;
        }
        if line.is_empty() || line.starts_with(['#', ';']) {
            continue;
        }
        match name {
            ".git" => {
                if let Some(v) = line.strip_prefix("gitdir:") {
                    path_setting(path, i, v, "Git 管理目录", f)
                }
            }
            "platformio.ini" | "local.properties" => {
                if let Some((k, v)) = line.split_once('=')
                    && matches!(
                        k.trim(),
                        "core_dir"
                            | "packages_dir"
                            | "platforms_dir"
                            | "sdk.dir"
                            | "ndk.dir"
                            | "java.home"
                    )
                {
                    let val = v.replace("\\:", ":").replace("\\\\", "\\");
                    path_setting(path, i, val.split(';').next().unwrap(), "工具链配置", f)
                }
            }
            "cargo.toml" | "pyproject.toml" => {
                if let Some(v) = toml_path(line) {
                    path_setting(path, i, &v.replace("\\\\", "\\"), "清单路径", f)
                }
            }
            "requirements.txt" | "go.mod" => {
                let source = line
                    .strip_prefix("-e ")
                    .or_else(|| line.split_once("=>").map(|(_, s)| s.trim()));
                if let Some(s) = source
                    && (s.starts_with('.') || Path::new(s).is_absolute())
                {
                    path_setting(path, i, s, "本地包", f)
                }
            }
            "docker-compose.yml" | "docker-compose.yaml" | "compose.yml" | "compose.yaml" => {
                let indent = raw.len() - raw.trim_start().len();
                if line == "volumes:" {
                    volume_indent = Some(indent);
                    continue;
                }
                if let Some(n) = volume_indent {
                    if indent <= n {
                        volume_indent = None
                    } else if let Some(s) = line.strip_prefix("- ") {
                        let s = s.trim_matches(['\'', '"']);
                        if let Some((src, _)) = s.split_once(":/") {
                            if ident(src) {
                                f.volumes.push((src.to_owned(), path.to_owned()))
                            } else {
                                path_setting(path, i, src, "容器挂载", f)
                            }
                        }
                    }
                }
            }
            _ => {
                if name == "cmakelists.txt" && line.contains("$ENV{IDF_PATH}") {
                    f.envs.push(("IDF_PATH".into(), path.to_owned()))
                }
                script(path, line, i, f)
            }
        }
    }
}
