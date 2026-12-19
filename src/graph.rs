use crate::{
    disk,
    registry::Apps,
    rules::{inside, package_name},
    scan::{self, Facts, Ref},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
};

fn status(p: &Path) -> &'static str {
    match disk::plain(p) {
        Ok(m) if m.is_dir() => "目录",
        Ok(_) => "文件",
        Err(e) if e.kind() == io::ErrorKind::NotFound => "未找到",
        _ => "未核实",
    }
}
fn relative(root: &Path, p: &Path) -> String {
    p.strip_prefix(root)
        .unwrap_or(p)
        .to_string_lossy()
        .into_owned()
}
fn applications(apps: &Apps, p: &Path) -> Vec<Value> {
    apps.for_path(p)
        .iter()
        .map(|(name, root, via)| json!({"name":name,"path":root,"via":via}))
        .collect()
}

// An edge names the declaring file, not a claim that the tool observed a write.
fn edge(root: &Path, r: &Ref) -> Value {
    let mut v = json!({"source":relative(root,&r.file),"kind":r.kind,"target":r.target});
    if r.line > 0 {
        v["line"] = r.line.into()
    }
    v
}
fn peer_ref(f: &Facts, r: &Ref) -> Value {
    json!({"project":f.root,"source":relative(&f.root,&r.file),"line":r.line,"kind":r.kind,"target":r.target})
}
fn historic(r: &Ref) -> bool {
    r.kind == "疑似原项目位置"
}
fn related_paths(a: &Path, b: &Path) -> bool {
    a.parent().is_some() && b.parent().is_some() && (inside(a, b) || inside(b, a))
}
// The same index serves individual queries and whole workspaces. Both owners and
// evidence use component boundaries (e.g. one folder name is not a string prefix).
pub struct Index<'a> {
    projects: &'a [Facts],
    paths: BTreeMap<PathBuf, Vec<(usize, usize)>>,
    roots: BTreeMap<PathBuf, usize>,
    names: BTreeMap<&'a str, Option<usize>>,
    warnings: u64,
    skips: u64,
}
impl<'a> Index<'a> {
    pub fn build(projects: &'a [Facts]) -> Self {
        let mut index = Self {
            projects,
            paths: BTreeMap::new(),
            roots: BTreeMap::new(),
            names: BTreeMap::new(),
            warnings: 0,
            skips: 0,
        };
        for (i, f) in projects.iter().enumerate() {
            index.roots.insert(disk::key(&f.root).into(), i);
            index.warnings += f.warnings;
            index.skips += f.links + f.skipped;
            for (name, _, _) in &f.needs {
                // None means more than one distinct project named the package.
                index
                    .names
                    .entry(name)
                    .and_modify(|id| {
                        if *id != Some(i) {
                            *id = None
                        }
                    })
                    .or_insert(Some(i));
            }
            for (j, r) in f.refs.iter().enumerate() {
                if !historic(r) && r.target.parent().is_some() {
                    index
                        .paths
                        .entry(disk::key(&r.target).into())
                        .or_default()
                        .push((i, j))
                }
            }
        }
        index
    }
    fn owner(&self, p: &Path) -> Option<usize> {
        Path::new(&disk::key(p))
            .ancestors()
            .find_map(|a| self.roots.get(a).copied())
    }
    fn uses(
        &self,
        selected: Option<usize>,
        p: &Path,
        parents: bool,
    ) -> impl Iterator<Item = (&Facts, &Ref)> {
        let norm = PathBuf::from(disk::key(p));
        let ancestors: Vec<_> = if parents {
            norm.ancestors()
                .skip(1)
                .filter_map(|a| self.paths.get(a))
                .collect()
        } else {
            Vec::new()
        };
        let subtree = self
            .paths
            .range(norm.clone()..)
            .take_while(move |(k, _)| k.starts_with(&norm))
            .map(|(_, v)| v);
        ancestors
            .into_iter()
            .chain(subtree)
            .flatten()
            .filter_map(move |&(i, j)| {
                let peer = &self.projects[i];
                (Some(i) != selected).then(|| (peer, &peer.refs[j]))
            })
    }
    fn signals(&self, root: &Path, selected: Option<usize>) -> Value {
        let current = selected.map(|i| &self.projects[i]);
        let skipped = self.skips - current.map_or(0, |f| f.skipped + f.links);
        let warnings = self.warnings - current.map_or(0, |f| f.warnings);
        let refs: Vec<_> = self
            .uses(selected, root, false)
            .map(|(f, r)| peer_ref(f, r))
            .collect();
        json!({"compared":self.projects.len()-usize::from(selected.is_some()),"peer_warnings":warnings,"peer_skips":skipped,"incoming":refs})
    }
    pub fn edges(&self) -> Vec<(usize, usize)> {
        let mut edges = BTreeSet::new();
        for (target, refs) in &self.paths {
            if let Some(owner) = self.owner(target) {
                for &(from, _) in refs {
                    if from != owner {
                        edges.insert((from, owner));
                    }
                }
            }
        }
        edges.into_iter().collect()
    }
}
fn agents(f: &Facts) -> Vec<Value> {
    let mut out = vec![];
    let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) else {
        return out;
    };
    let mut roots = vec![(&f.root, "当前路径")];
    roots.extend(
        f.refs
            .iter()
            .filter(|r| historic(r))
            .map(|r| (&r.target, "旧路径线索")),
    );
    let mut check = |path: &Path, file: &Path| {
        for (root, basis) in &roots {
            if disk::key(path) == disk::key(root) {
                out.push(json!({"source":file,"kind":basis,"target":root}))
            }
        }
    };
    let daemons = home.join(r".codegraph\daemons");
    if disk::plain(&daemons).is_ok()
        && let Ok(list) = fs::read_dir(&daemons)
    {
        for e in list.flatten().take(1024) {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "json")
                && let Ok(data) = disk::read_small(&p)
                && let Ok(j) = serde_json::from_str::<Value>(&data)
                && let Some(s) = j["root"].as_str()
            {
                check(Path::new(s), &p)
            }
        }
    }
    let config = home.join(r".codex\config.toml");
    if disk::plain(&config).is_ok()
        && let Ok(t) = disk::read_small(&config)
    {
        for line in t.lines() {
            if let Some(val) = line
                .trim()
                .strip_prefix("[projects.")
                .and_then(|s| s.strip_suffix(']'))
            {
                let val = val.trim_matches(['\'', '"']).replace("\\\\", "\\");
                check(Path::new(&val), &config)
            }
        }
    }
    out
}
fn manifests(f: &Facts, index: &Index, selected: Option<usize>) -> (Vec<Value>, Vec<Value>) {
    let mut local = vec![];
    let mut declared = BTreeMap::<String, BTreeSet<&str>>::new();
    let mut pkg = BTreeMap::<&str, Vec<&Path>>::new();
    for (n, path) in &f.packages {
        pkg.entry(n).or_default().push(path)
    }
    let mut needs = f.needs.iter().collect::<Vec<_>>();
    needs.sort();
    for (name, src, workspace) in needs {
        if *workspace {
            if let Some(targets) = pkg.get(name.as_str())
                && targets.len() == 1
            {
                local.push(json!({"source":relative(&f.root,src),"kind":"工作区包","name":name,"target":relative(&f.root,targets[0])}));
            } else {
                local.push(json!({"source":relative(&f.root,src),"kind":"工作区包未唯一定位","name":name,"target":name}));
            }
        } else {
            declared
                .entry(relative(&f.root, src))
                .or_default()
                .insert(name);
        }
    }
    let libraries = declared
        .into_iter()
        .map(|(source, deps)| {
            let also: Vec<_> = deps
                .iter()
                .filter(|n| {
                    index
                        .names
                        .get(**n)
                        .is_some_and(|owner| owner.is_none() || *owner != selected)
                })
                .collect();
            json!({"source":source,"npm":deps,"also_named":also})
        })
        .collect();
    (local, libraries)
}
pub fn preview(
    f: &Facts,
    index: &Index,
    selected: Option<usize>,
    apps: &Apps,
    fast: bool,
    check_agents: bool,
) -> Value {
    let mut v = index.signals(&f.root, selected);
    v["mode"] = "preview".into();
    v["root"] = json!(f.root);
    v["fast"] = fast.into();
    v["space"] = f.space.json(fast);
    v["categories"] = json!(f.groups);
    v["manifests"] = f.manifests.into();
    v["skipped"] = f.skipped.into();
    v["links"] = f.links.into();
    v["link_samples"] = json!(
        f.link_samples
            .iter()
            .map(|(src, t)| json!([relative(&f.root, src), t]))
            .collect::<Vec<_>>()
    );
    v["warnings"] = f.warnings.into();
    v["notes"] = json!(f.notes);
    if check_agents {
        v["agent_records"] = json!(agents(f))
    }
    let (mut graph, libraries) = manifests(f, index, selected);
    v["declarations"] = libraries.into();
    let mut paths = BTreeMap::<String, (&Path, Vec<usize>)>::new();
    for r in &f.refs {
        let i = graph.len();
        graph.push(edge(&f.root, r));
        paths
            .entry(disk::key(&r.target))
            .or_insert((&r.target, vec![]))
            .1
            .push(i);
    }
    let mut review = vec![];
    for (_, (target, indices)) in paths {
        let internal = inside(target, &f.root);
        let mut uses = vec![];
        let mut other_count = 0;
        for (peer, r) in index.uses(selected, target, true) {
            other_count += 1;
            if uses.len() < 8 {
                uses.push(peer_ref(peer, r));
            }
        }
        let kinds = indices
            .iter()
            .map(|i| graph[*i]["kind"].as_str().unwrap())
            .collect::<BTreeSet<_>>();
        let state = status(target);
        let decision = if kinds.contains("外部文档或个人数据") {
            "保护文档"
        } else if kinds.contains("疑似原项目位置") {
            "核对旧路径"
        } else if other_count > 0 {
            "多项目引用或路径重叠"
        } else if internal {
            continue;
        } else if state == "未找到" {
            "失效或未安装"
        } else if kinds.contains("Git 工作树") || kinds.contains("Git 管理目录") {
            "保护工作树"
        } else {
            "外部引用，保留"
        };
        let mut item = json!({"path":target,"state":state,"decision":decision,"edges":indices,"other_refs":uses,"other_count":other_count,"apps":applications(apps,target)});
        if let Some(id) = index.owner(target)
            && Some(id) != selected
        {
            item["inside_peer"] = json!(index.projects[id].root)
        }
        review.push(item);
    }
    for (name, src) in &f.volumes {
        graph.push(json!({"source":relative(&f.root,src),"kind":"声明的容器卷","target":name}))
    }
    for (name, src) in &f.envs {
        graph.push(json!({"source":relative(&f.root,src),"kind":"依赖环境变量","target":name}))
    }
    v["edges"] = graph.into();
    v["review"] = review.into();
    v["apps"] = applications(apps, &f.root).into();
    v["registry_skips"] = apps.failures.into();
    v["nested_apps"] = json!(
        apps.items
            .iter()
            .filter(|(_, p, _)| inside(p, &f.root) && disk::key(p) != disk::key(&f.root))
            .map(|(n, p, field)| json!({"name":n,"path":p,"via":field}))
            .collect::<Vec<_>>()
    );
    v
}
pub fn explain(p: &Path, peers: &[Facts], apps: &Apps) -> Value {
    let mut v = Index::build(peers).signals(p, None);
    if let Some(native) = crate::native::inspect(p) {
        v["native"] = native;
        v["description"] = json!(crate::version::description(p));
    }
    if let Some(consumers) = crate::native::nearby_consumers(p) {
        v["adjacent_exes"] = consumers
    }
    let (matches, skipped) = crate::ownership::manifests(p);
    v["membership"] = matches.into();
    v["membership_skips"] = skipped.into();
    v["mode"] = "file".into();
    v["path"] = json!(p);
    v["apps"] = applications(apps, p).into();
    v["registry_skips"] = apps.failures.into();
    if let Some(root) = scan::root_for(p) {
        v["project"] = json!(root)
    }
    for parent in p.ancestors().skip(1) {
        let manifest = parent.join("package.json");
        if let Some(name) = package_name(&manifest) {
            v["package"] = json!({"name":name,"manifest":manifest});
            break;
        }
    }
    let mut refs = vec![];
    for peer in peers {
        for r in &peer.refs {
            if !historic(r) && related_paths(&r.target, p) && !inside(&r.target, p) {
                refs.push(peer_ref(peer, r))
            }
        }
    }
    v["parent_refs"] = refs.into();
    v["classification"] = scan::classify(p).into();
    if let Ok(info) = disk::info(p) {
        v["path_bytes"] = info.bytes.into();
        v["allocated_bytes"] = info.allocated.into();
        v["links"] = info.links.into();
        v["single_path_estimate"] = (if info.links > 1 { 0 } else { info.allocated }).into();
        if info.links > 1 {
            let others = disk::aliases(p);
            v["alias_apps"] = json!(
                others
                    .iter()
                    .filter(|x| disk::key(x) != disk::key(p))
                    .filter_map(|x| {
                        let a = applications(apps, x);
                        (!a.is_empty()).then(|| json!({"path":x,"apps":a}))
                    })
                    .collect::<Vec<_>>()
            );
            v["aliases"] = json!(others)
        }
    } else {
        v["note"] = "不能读取底层文件信息".into()
    }
    v
}

// Keep safety indicators and counts even when lists are shortened.
pub fn summary(mut v: Value) -> Value {
    if let Some(Value::Array(reports)) = v.get_mut("reports") {
        for child in reports {
            *child = summary(child.take());
        }
    }
    if let Some(entries) = v
        .get_mut("components")
        .and_then(|c| c["items"].as_array_mut())
    {
        for entry in entries {
            if let Some(obj) = entry["imports"].as_object_mut() {
                for kind in ["direct", "delayed"] {
                    if let Some(Value::Array(a)) = obj.remove(kind) {
                        obj.insert(format!("{kind}_count"), a.len().into());
                    }
                }
            }
        }
    }
    v["summary"] = true.into();
    if let Some(obj) = v.as_object_mut() {
        if let Some(Value::Array(edges)) = obj.remove("edges") {
            obj.insert("edge_count".into(), edges.len().into());
            if let Some(Value::Array(items)) = obj.get_mut("review") {
                items.sort_by_key(|x| std::cmp::Reverse(x["other_count"].as_u64().unwrap_or(0)));
                for item in items {
                    if let Some(i) = item["edges"][0].as_u64()
                        && let Some(edge) = edges.get(i as usize)
                    {
                        item["source"] = edge["source"].clone();
                        item["kind"] = edge["kind"].clone();
                    }
                    if let Some(map) = item.as_object_mut() {
                        map.remove("edges");
                        map.remove("other_refs");
                    }
                }
            }
        }
        if let Some(Value::Array(d)) = obj.remove("declarations") {
            let n: usize = d
                .iter()
                .filter_map(|x| x["npm"].as_array())
                .map(Vec::len)
                .sum();
            obj.insert("npm_declarations".into(), n.into());
        }
        obj.remove("link_samples");
        if let Some(Value::Object(pe)) = obj.get_mut("native") {
            for k in ["direct", "delayed"] {
                if let Some(Value::Array(list)) = pe.remove(k) {
                    pe.insert(format!("{k}_count"), list.len().into());
                }
            }
        }
        for k in [
            "review",
            "incoming",
            "agent_records",
            "apps",
            "aliases",
            "parent_refs",
            "nested_apps",
            "alias_apps",
            "membership",
        ] {
            if let Some(Value::Array(rows)) = obj.get_mut(k) {
                let count = rows.len();
                rows.truncate(6);
                obj.insert(format!("{k}_count"), count.into());
            }
        }
    }
    v
}
