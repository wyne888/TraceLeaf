use crate::{disk, rules};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Space {
    pub files: u64,
    pub bytes: u64,
    unique: u64,
    allocated: u64,
    shared: u64,
    outside: u64,
    pub unknown: u64,
    pub changing: u64,
    multi: HashMap<disk::Id, (u64, u64, u32, u32)>,
}
impl Space {
    pub fn account(&mut self, bytes: u64, info: Option<disk::Info>) {
        self.files += 1;
        self.bytes += bytes;
        let Some(i) = info else {
            self.unknown += 1;
            return;
        };
        if i.bytes != bytes {
            self.changing += 1
        }
        if let Some(id) = i.id {
            let e = self
                .multi
                .entry(id)
                .or_insert((i.bytes, i.allocated, i.links, 0));
            if (e.0, e.1, e.2) != (i.bytes, i.allocated, i.links) {
                self.changing += 1
            }
            e.3 += 1;
        } else {
            self.allocated += i.allocated;
            self.unique += i.bytes;
        }
    }
    pub fn finish(&mut self) {
        for (_, (len, allocated, links, seen)) in std::mem::take(&mut self.multi) {
            self.unique += len;
            self.allocated += allocated;
            if links != seen {
                if seen > links {
                    self.changing += 1
                }
                self.shared += allocated;
                self.outside += 1;
            }
        }
    }
    pub fn json(&self, fast: bool) -> Value {
        let mut r = json!({"files":self.files,"path_bytes":self.bytes});
        if !fast {
            r["unique_bytes"] = self.unique.into();
            r["allocated_bytes"] = self.allocated.into();
            r["outside_link_groups"] = self.outside.into();
            r["outside_link_bytes"] = self.shared.into();
            r["all_paths_removed_estimate"] = if self.changing == 0 {
                Value::from(self.allocated - self.shared)
            } else {
                Value::Null
            };
            r["unmeasured_files"] = self.unknown.into();
            r["size_changes"] = self.changing.into();
        }
        r
    }
}

#[derive(PartialEq, Eq, Clone, Ord, PartialOrd, Debug)]
pub struct Ref {
    pub file: PathBuf,
    pub line: usize,
    pub kind: &'static str,
    pub target: PathBuf,
}
#[derive(Default)]
pub struct Facts {
    pub root: PathBuf,
    pub refs: Vec<Ref>,
    pub packages: Vec<(String, PathBuf)>,
    pub needs: Vec<(String, PathBuf, bool)>,
    pub envs: Vec<(String, PathBuf)>,
    pub volumes: Vec<(String, PathBuf)>,
    pub warnings: u64,
    pub notes: Vec<String>,
    pub manifests: u64,
    pub links: u64,
    pub skipped: u64,
    pub link_samples: Vec<(PathBuf, PathBuf)>,
    pub groups: BTreeMap<&'static str, (u64, u64)>,
    pub space: Space,
}
impl Facts {
    pub fn warn(&mut self, file: &Path, issue: &str) {
        self.warnings += 1;
        if self.notes.len() < 6 {
            self.notes.push(format!(
                "{} · {}",
                file.strip_prefix(&self.root).unwrap_or(file).display(),
                issue
            ));
        }
    }
    pub fn reference(&mut self, file: &Path, line: usize, kind: &'static str, target: PathBuf) {
        if self.refs.len() < 8192 {
            self.refs.push(Ref {
                file: file.to_owned(),
                line,
                kind,
                target,
            })
        } else if self.refs.len() == 8192 {
            self.warn(file, "路径引用过多，结果有截断");
            self.refs.push(Ref {
                file: file.to_owned(),
                line,
                kind,
                target,
            })
        }
    }
}

pub fn classify(path: &Path) -> &'static str {
    let parts: Vec<_> = path.iter().filter_map(|c| c.to_str()).collect();
    if parts.iter().any(|x| x.eq_ignore_ascii_case(".git")) {
        return "版本历史";
    }
    if parts.iter().any(|x| {
        matches!(
            *x,
            "node_modules" | ".venv" | "venv" | "vendor" | "site-packages"
        )
    }) {
        return "依赖与环境";
    }
    let file = parts.last().copied().unwrap_or("");
    let ext = file.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if matches!(ext.as_str(), "exe" | "dll" | "sys" | "pyd") {
        return "程序与组件";
    }
    if matches!(ext.as_str(), "msi" | "msix" | "appx" | "msixbundle") {
        return "安装包";
    }
    if file.starts_with(".env")
        || file.ends_with(".pem")
        || file.ends_with(".key")
        || file.ends_with(".pfx")
        || file.ends_with(".jks")
    {
        return "配置与密钥";
    }
    if parts.iter().any(|x| {
        matches!(
            *x,
            ".local-storage" | "uploads" | "backups" | "database" | "data" | "storage"
        )
    }) || matches!(
        file.rsplit('.').next(),
        Some("db" | "sqlite" | "sqlite3" | "sql" | "docx" | "pdf" | "xlsx" | "psd" | "blend")
    ) {
        return "数据与文档";
    }
    if parts.iter().any(|x| {
        matches!(
            *x,
            "dist" | "target" | "build" | ".pio" | ".gradle" | ".next"
        )
    }) {
        return "疑似构建产物";
    }
    if parts.iter().any(|x| {
        matches!(
            *x,
            ".codegraph" | ".cache" | "__pycache__" | ".pytest_cache" | ".playwright-mcp" | ".qa"
        )
    }) {
        return "缓存与测试";
    }
    "源码及其他"
}
fn exclude(name: &str) -> bool {
    matches!(
        name,
        "node_modules"
            | ".git"
            | ".hg"
            | ".svn"
            | "venv"
            | ".venv"
            | "site-packages"
            | "dist"
            | "build"
            | "target"
            | "vendor"
            | ".gradle"
            | ".next"
            | ".cache"
            | ".codegraph"
            | "__pycache__"
            | ".pio"
            | ".qa"
            | ".local-storage"
            | ".pnpm-store"
            | ".idea"
    )
}
pub fn marker(p: &Path) -> bool {
    [
        ".git",
        "package.json",
        "Cargo.toml",
        "pyproject.toml",
        "go.mod",
        "CMakeLists.txt",
        "platformio.ini",
        "pnpm-workspace.yaml",
        "settings.gradle",
        "settings.gradle.kts",
        "docker-compose.yml",
        "compose.yaml",
        "requirements.txt",
    ]
    .iter()
    .any(|k| fs::symlink_metadata(p.join(k)).is_ok())
}
pub fn root_for(path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .skip(1)
        .find(|d| d.parent().is_some() && marker(d))
        .map(Path::to_path_buf)
}
fn handle_link(f: &mut Facts, path: &Path, inspect: bool) {
    f.links += 1;
    if !inspect && f.link_samples.len() >= 4 {
        return;
    }
    if let Ok(other) = fs::read_link(path) {
        if inspect
            && let Some(s) = other.to_str()
            && let Some(target) =
                disk::normalize(path.parent().unwrap(), s.strip_prefix(r"\\?\").unwrap_or(s))
        {
            f.reference(path, 0, "链接指向", target);
        }
        if f.link_samples.len() < 4 {
            f.link_samples.push((path.to_owned(), other))
        }
    }
}

pub fn scan(root: PathBuf, fast: bool, metadata_only: bool) -> Facts {
    let mut f = Facts {
        root: root.clone(),
        ..Facts::default()
    };
    let mut stack = vec![(root.clone(), true, 0)];
    while let Some((dir, inspect, depth)) = stack.pop() {
        if depth > 128 {
            f.warn(&dir, "目录太深");
            continue;
        }
        if !fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir() && !disk::remote_or_link(&m)) {
            f.warn(&dir, "目录已变化或不可读");
            continue;
        }
        let Ok(items) = fs::read_dir(&dir) else {
            f.warn(&dir, "无法列出目录");
            continue;
        };
        for item in items {
            let Ok(e) = item else {
                f.warn(&dir, "部分条目不可读");
                continue;
            };
            let path = e.path();
            let Ok(m) = e.metadata() else {
                f.warn(&path, "无法读取属性");
                continue;
            };
            if disk::is_link(&m) {
                handle_link(&mut f, &path, inspect);
                continue;
            }
            if disk::remote_or_link(&m) {
                f.skipped += 1;
                continue;
            }
            let name = e.file_name().to_string_lossy().to_lowercase();
            if m.is_dir() {
                if inspect && name == ".git" {
                    rules::worktrees(&path, &mut f)
                }
                if inspect && name == "node_modules" {
                    rules::pnpm(&path, &mut f)
                }
                if inspect && matches!(name.as_str(), ".venv" | "venv") {
                    rules::venv(&path, &mut f)
                }
                let next = inspect && !exclude(&name);
                if next || !metadata_only {
                    stack.push((path, next, depth + 1))
                }
            } else if m.is_file() {
                if inspect && rules::relevant(&name) {
                    if f.manifests < 4096 {
                        f.manifests += 1;
                        rules::parse(&path, &name, &mut f)
                    } else if f.manifests == 4096 {
                        f.warn(&path, "清单数量超过限制");
                        f.manifests += 1
                    }
                }
                if !metadata_only {
                    let cat = classify(path.strip_prefix(&root).unwrap());
                    let entry = f.groups.entry(cat).or_default();
                    entry.0 += 1;
                    entry.1 += m.len();
                    let info = if fast { None } else { disk::info(&path).ok() };
                    f.space.account(m.len(), info);
                }
            }
        }
    }
    f.space.finish();
    f.refs.sort();
    f.refs.dedup();
    f
}
