use serde_json::Value;
use std::io::IsTerminal;
use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, Write},
    path::PathBuf,
    process::ExitCode,
    time::Instant,
};
use traceleaf::{catalog, disk, graph, registry::Apps, rules, scan};

const HELP: &str = r#"TraceLeaf 0.3  ·  Windows 本机只读分析
  traceleaf apps                       列出能定位到目录的应用
  traceleaf app <名称或编号>           分析应用和安装目录中的程序文件
  traceleaf workspace <工作区>         逐个分析一级目录并互相检查引用
  traceleaf project <项目目录>  [--peer <另一个项目>] [--workspace <工作区>] [--agents] [--fast] [--json]
  traceleaf file <文件>        [--peer <项目>] [--workspace <工作区>] [--json]
  traceleaf <文件或目录>       自动选择模式

  --peer       可重复，提供用于交叉检查的项目。只读清单和脚本
  --workspace  将此目录下不重叠的一级子目录作为对照项目
  --agents     只匹配当前用户的 CodeGraph 登记和 Codex 项目路径
  --measure    后跟一处已发现的外部引用目录，单独统计大小，可重复使用
  --fast       跳过逐文件的硬链接与分配空间检查
  --json       将结构化分析结果写到标准输出
  --html       将离线报告写到标准输出，适用于 app、project 和 workspace
  --summary    输出精简 JSON，省略依赖名全表，最多列 6 条重点关系

示例
  traceleaf project "D:\Projects\Demo" --workspace "D:\Projects" --agents
  traceleaf file "D:\Tools\bin\tool.exe" --peer "D:\Projects\Demo"

不会执行项目代码、删除文件或写入数据库。建议只选项目目录，不要选整块磁盘。"#;
fn parse_path(raw: &str) -> Result<PathBuf, String> {
    let base = env::current_dir().map_err(|e| e.to_string())?;
    let p =
        disk::normalize(&base, raw).ok_or_else(|| format!("需要本地盘上的有效路径，收到 {raw}"))?;
    if p.parent().is_none() {
        return Err("不接受磁盘根目录，请指定项目或文件".into());
    }
    disk::plain(&p).map_err(|e| format!("{} · {e}", p.display()))?;
    Ok(p)
}
fn run(args: Vec<String>) -> Result<Value, String> {
    let timer = Instant::now();
    let mut it = args.into_iter().peekable();
    let apps = Apps::load();
    let action = match it.peek().map(String::as_str) {
        Some("project" | "file" | "app" | "workspace" | "apps") => it.next(),
        _ => None,
    };
    if action.as_deref() == Some("apps") {
        if !it.all(|a| a == "--json" || a == "--summary") {
            return Err("请使用 traceleaf apps 列出应用".into());
        }
        return Ok(
            serde_json::json!({"schema":1,"mode":"apps","programs":catalog::programs(&apps),"registry_skips":apps.failures,"ms":timer.elapsed().as_millis() as u64}),
        );
    }
    let raw = it.next().ok_or("缺少分析路径")?;
    let app = action.as_deref() == Some("app");
    let batch = action.as_deref() == Some("workspace");
    let target = if app {
        catalog::select(&catalog::programs(&apps), &raw)?
    } else {
        parse_path(&raw)?
    };
    let folder = disk::plain(&target).map_err(|e| e.to_string())?.is_dir();
    if !folder && (batch || app) {
        return Err("这里需要文件夹路径".into());
    }
    if action.as_deref() == Some(if folder { "file" } else { "project" }) {
        return Err("模式与路径类型不一致。project 接受目录，file 接受单个文件".into());
    }
    let mut fast = false;
    let mut agents = false;
    let mut measure = BTreeMap::new();
    let mut peer_paths = BTreeMap::new();
    let mut skips = 0;
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--fast" if folder => fast = true,
            "--agents" if folder => agents = true,
            "--json" | "--summary" => (),
            "--html" if folder => (),
            _ if batch => {
                return Err("工作区扫描支持 --agents、--fast、--json、--summary 或 --html".into());
            }
            "--measure" if folder => {
                let path = parse_path(&it.next().ok_or("缺少外部目录")?)?;
                if !path.is_dir() || rules::inside(&target, &path) || rules::inside(&path, &target)
                {
                    return Err("只能单独统计与项目根目录不重叠的外部目录".into());
                }
                measure.insert(disk::key(&path), path);
            }
            "--workspace" | "--peer" => {
                let p = parse_path(&it.next().ok_or("缺少对照目录")?)?;
                if !p.is_dir() {
                    return Err(format!("{} 不是目录", p.display()));
                }
                if arg == "--peer" {
                    if folder && (rules::inside(&target, &p) || rules::inside(&p, &target)) {
                        return Err("独立的对照项目不可与目标目录重叠".into());
                    }
                    peer_paths.insert(disk::key(&p), p);
                } else {
                    for e in fs::read_dir(p).map_err(|e| e.to_string())? {
                        let Ok(e) = e else {
                            skips += 1;
                            continue;
                        };
                        let Ok(m) = e.metadata() else {
                            skips += 1;
                            continue;
                        };
                        let path = e.path();
                        if !m.is_dir() {
                            continue;
                        }
                        if disk::remote_or_link(&m)
                            || e.file_name().to_string_lossy().starts_with('.')
                            || e.file_name() == "node_modules"
                        {
                            skips += 1;
                            continue;
                        }
                        if folder
                            && (rules::inside(&target, &path) || rules::inside(&path, &target))
                        {
                            if disk::key(&path) != disk::key(&target) {
                                skips += 1
                            }
                            continue;
                        }
                        peer_paths.insert(disk::key(&path), path);
                    }
                }
            }
            _ => return Err(format!("不支持这个参数或模式 {arg}，可用 --help 查看用法")),
        }
    }
    if batch {
        let mut v = catalog::workspace(&target, &apps, fast, agents)?;
        v["schema"] = 1.into();
        v["ms"] = (timer.elapsed().as_millis() as u64).into();
        return Ok(v);
    }
    let peers = peer_paths
        .into_values()
        .map(|p| scan::scan(p, true, true))
        .collect::<Vec<_>>();
    let mut report = if folder {
        let f = scan::scan(target, fast, false);
        let mut v = graph::preview(&f, &graph::Index::build(&peers), None, &apps, fast, agents);
        if app {
            v["mode"] = "app".into();
            v["components"] = catalog::components(&f.root);
        }
        for (_, p) in measure {
            let Some(item) = v["review"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|r| disk::key(std::path::Path::new(s(&r["path"]))) == disk::key(&p))
            else {
                return Err(format!("{} 不在已发现的引用目录中，未扫描", p.display()));
            };
            let external = scan::scan(p, fast, false);
            item["external_space"] = external.space.json(fast);
            item["external_skips"] = (external.links + external.skipped + external.warnings).into();
        }
        v
    } else {
        graph::explain(&target, &peers, &apps)
    };
    report["schema"] = 1.into();
    report["workspace_skips"] = skips.into();
    report["ms"] = Value::from(timer.elapsed().as_millis() as u64);
    Ok(report)
}
fn s(v: &Value) -> &str {
    v.as_str().unwrap_or("—")
}
fn n(v: &Value) -> u64 {
    v.as_u64().unwrap_or_default()
}
fn rows(v: &Value) -> &[Value] {
    v.as_array().map(|x| &x[..]).unwrap_or(&[])
}
fn amount(v: &Value) -> String {
    let x = n(v);
    if x < 1024 {
        return format!("{x} B");
    }
    let i = if x >= 1 << 30 {
        3
    } else if x >= 1 << 20 {
        2
    } else {
        1
    };
    format!(
        "{:.2} {}",
        (x as f64) / 1024f64.powi(i),
        ["B", "KiB", "MiB", "GiB"][i as usize]
    )
}
fn show_apps(v: &Value) {
    for a in rows(v) {
        println!(
            "  可能属于  {}  ·  {}  ({})",
            s(&a["name"]),
            s(&a["path"]),
            match s(&a["via"]) {
                "DisplayIcon" => "应用图标位置",
                "ProductRegistry" => "软件登记路径",
                "PythonCore/InstallPath" => "解释器登记位置",
                _ => "安装目录",
            }
        )
    }
}
fn evidence(v: &Value) -> String {
    let line = n(&v["line"]);
    if line > 0 {
        format!("{} 第 {line} 行", s(&v["source"]))
    } else {
        s(&v["source"]).to_string()
    }
}
fn render(v: &Value) {
    println!("TraceLeaf · 只读分析    {} ms", v["ms"]);
    if v["mode"] == "apps" {
        print_catalog(&v["programs"]);
        return;
    }
    if v["mode"] == "workspace" {
        println!(
            "{}    {} 个文件夹",
            s(&v["root"]),
            rows(&v["reports"]).len()
        );
        let mut list = rows(&v["reports"]).iter().collect::<Vec<_>>();
        list.sort_by_key(|r| std::cmp::Reverse(n(&r["space"]["path_bytes"])));
        for item in list {
            println!(
                "{:>12}   {}    {} 处待核对引用   {} 处来自其他目录的引用",
                amount(&item["space"]["path_bytes"]),
                s(&item["root"]),
                rows(&item["review"]).len(),
                rows(&item["incoming"]).len()
            )
        }
        println!(
            "另有 {} 个散放文件。大小含个人文件，不等于可清理空间。",
            v["loose_files"]
        );
        return;
    }
    if v["mode"] == "file" {
        if let Some(desc) = v["description"].as_str() {
            println!("文件说明  {desc}")
        }
        println!("文件  {}\n类型  {}", s(&v["path"]), s(&v["classification"]));
        if v["path_bytes"].is_number() {
            println!(
                "大小  {}    分配  {}    硬链接数  {}",
                amount(&v["path_bytes"]),
                amount(&v["allocated_bytes"]),
                v["links"]
            )
        } else {
            println!("  {}", s(&v["note"]))
        }
        for a in rows(&v["aliases"]) {
            println!("  同一份数据  {}", s(a))
        }
        if n(&v["links"]) > 1 {
            println!("只移除此路径预计释放 0 B，其他硬链接仍持有数据。");
            if n(&v["links"]) > rows(&v["aliases"]).len() as u64 {
                println!("  硬链接路径未能全部列出。")
            }
        }
        for row in rows(&v["membership"]) {
            println!("{}  {}", s(&row["kind"]), s(&row["source"]))
        }
        if let Some(root) = v["project"].as_str() {
            println!("最近的项目标记  {root}")
        }
        if v["package"].is_object() {
            println!(
                "包清单  {}  ·  {}",
                s(&v["package"]["name"]),
                s(&v["package"]["manifest"])
            )
        }
        show_apps(&v["apps"]);
        if let Some(check) = v.get("adjacent_exes") {
            for host in rows(&check["matches"]) {
                println!(
                    "  同目录程序声明依赖此名称  {}  ({})",
                    s(&host["path"]),
                    if host["delayed"] == true {
                        "按需加载"
                    } else {
                        "普通依赖"
                    }
                );
            }
            if check["limited"] == true || n(&check["read_errors"]) > 0 {
                println!("  同目录程序未全部核实。")
            }
        }
        if let Some(native) = v.get("native") {
            if let Some(error) = native["error"].as_str() {
                println!("  {error}")
            } else {
                println!(
                    "程序声明  {} 项普通依赖，{} 项按需加载",
                    rows(&native["direct"]).len(),
                    rows(&native["delayed"]).len()
                );
                for (name, list) in native["local_candidates"].as_object().unwrap() {
                    for loc in rows(list) {
                        let kind = if rows(&native["delayed"]).iter().any(|s| s == name) {
                            "按需加载"
                        } else {
                            "普通依赖"
                        };
                        println!("  {name}  →  {}  ({kind}，候选位置)", s(loc))
                    }
                }
                println!("完整清单见 --json。实际运行时还可能载入其他组件。")
            }
        }
        for r in rows(&v["parent_refs"]) {
            println!("  所在目录被引用  {}  ·  {}", s(&r["project"]), evidence(r))
        }
        if v["project"].is_null()
            && rows(&v["apps"]).is_empty()
            && rows(&v["membership"]).is_empty()
        {
            println!("没有查到所属项目或软件。请先保留这个文件。")
        }
        println!("路径和清单只能提供归属线索，无法证明创建者。");
    } else {
        if v["mode"] == "app" {
            println!("应用目录  {}", s(&v["root"]));
            for c in rows(&v["components"]["items"]) {
                let t = &c["imports"];
                if t.get("error").is_some() {
                    println!("  {}  依赖表读取不完整", s(&c["file"]));
                    continue;
                }
                println!(
                    "  {}    {} 项普通依赖  {} 项按需加载",
                    s(&c["file"]),
                    rows(&t["direct"]).len(),
                    rows(&t["delayed"]).len()
                )
            }
            println!("直接删除安装目录可能使软件无法启动。卸载请使用 Windows 设置。")
        } else {
            println!("删除项目预览  {}", s(&v["root"]));
        }
        let b = &v["space"];
        println!(
            "{} 个文件    按路径合计 {}    跳过链接 {}    未取回项 {}",
            b["files"],
            amount(&b["path_bytes"]),
            v["links"],
            v["skipped"]
        );
        if v["fast"] == true {
            println!("快速模式未核对硬链接，不估算释放空间。")
        } else {
            println!(
                "已核实文件去重 {}    已分配 {}    另有路径的文件 {} 组 ({})",
                amount(&b["unique_bytes"]),
                amount(&b["allocated_bytes"]),
                b["outside_link_groups"],
                amount(&b["outside_link_bytes"])
            );
            if !b["all_paths_removed_estimate"].is_null() {
                println!(
                    "若移除目录内全部文件，已核实部分预计释放 {}（含源码，不含目录外资源）",
                    amount(&b["all_paths_removed_estimate"])
                );
            } else {
                println!("文件在扫描期间发生变化，无法估计回收量。")
            }
            if n(&b["unmeasured_files"]) > 0 {
                println!(
                    "  注意  {} 个文件无法核实分配情况，已排除",
                    b["unmeasured_files"]
                )
            }
        }
        println!("\n目录构成 · 按路径统计");
        for (k, a) in v["categories"].as_object().unwrap() {
            println!("  {k}    {}  ·  {} 个文件", amount(&a[1]), a[0])
        }
        if !rows(&v["nested_apps"]).is_empty() {
            println!("  目录内还登记了独立软件，应单独处理。");
            show_apps(&v["nested_apps"])
        }
        show_apps(&v["apps"]);
        println!("\n引用关系 · 检查 {} 份清单或脚本", v["manifests"]);
        for r in rows(&v["review"]).iter().take(30) {
            let e = &v["edges"][n(&r["edges"][0]) as usize];
            println!(
                "  [{}] {}  ({})",
                s(&r["decision"]),
                s(&r["path"]),
                s(&r["state"])
            );
            println!("      {} · {}", s(&e["kind"]), evidence(e));
            show_apps(&r["apps"]);
            if let Some(stats) = r.get("external_space") {
                println!(
                    "      单独统计 {} 个文件，按路径合计 {}；跳过或警告 {} 项。未计入项目回收量。",
                    stats["files"],
                    amount(&stats["path_bytes"]),
                    r["external_skips"]
                );
            }
            for o in rows(&r["other_refs"]).iter().take(3) {
                println!("      其他引用  {} · {}", s(&o["project"]), evidence(o))
            }
        }
        if rows(&v["review"]).len() > 30 {
            println!("  其余引用见 --json 输出。")
        }
        for e in rows(&v["edges"])
            .iter()
            .filter(|x| {
                matches!(
                    s(&x["kind"]),
                    "工作区包" | "工作区包未唯一定位" | "声明的容器卷" | "依赖环境变量"
                )
            })
            .take(20)
        {
            println!(
                "  {}  →  {}  ({})",
                evidence(e),
                s(&e["target"]),
                s(&e["kind"])
            )
        }
        for item in rows(&v["declarations"]).iter().take(12) {
            println!(
                "  {} 声明 {} 个 npm 依赖；对照范围内 {} 个同名",
                s(&item["source"]),
                rows(&item["npm"]).len(),
                rows(&item["also_named"]).len()
            )
        }
        for a in rows(&v["agent_records"]) {
            println!("  工具记录 · {}  {}", s(&a["kind"]), s(&a["source"]))
        }
        if rows(&v["review"]).is_empty() && rows(&v["edges"]).is_empty() {
            println!("  暂未从已支持的清单和脚本发现路径引用。")
        }
        for sample in rows(&v["link_samples"]) {
            println!("  跳过链接  {} → {}", s(&sample[0]), s(&sample[1]))
        }
    }
    println!("\n交叉检查  {} 个对照项目", v["compared"]);
    for e in rows(&v["incoming"]).iter().take(24) {
        println!(
            "  ⚠ 其他项目指向目标  {} · {} → {}",
            s(&e["project"]),
            evidence(e),
            s(&e["target"])
        )
    }
    let count = [
        "warnings",
        "peer_warnings",
        "workspace_skips",
        "membership_skips",
        "peer_skips",
    ]
    .iter()
    .map(|k| n(&v[*k]))
    .sum::<u64>();
    if count > 0 {
        println!("另有 {count} 项跳过或读取失败，覆盖不完整。");
        for e in rows(&v["notes"]) {
            println!("  {}", s(e))
        }
    }
    if n(&v["registry_skips"]) > 0 {
        println!("安装登记读取不完整，可能漏掉软件归属。")
    }
    println!("没有查到引用的文件，也可能仍在使用。");
}
fn print_catalog(list: &Value) {
    for (i, r) in rows(list).iter().enumerate() {
        println!("{:>3}  {}  ·  {}", i + 1, s(&r["name"]), s(&r["root"]))
    }
    println!("共 {} 项，只列出能找到安装目录的软件。", rows(list).len())
}
fn input() -> Option<String> {
    let mut line = String::new();
    io::stdin().read_line(&mut line).ok()?;
    (!line.trim().is_empty()).then(|| line.trim().to_owned())
}
fn main() -> ExitCode {
    let mut args: Vec<_> = env::args_os()
        .skip(1)
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    let terminal = io::stdin().is_terminal() && io::stdout().is_terminal();
    let interactive = args.is_empty() && terminal;
    if interactive {
        println!(
            "TraceLeaf · 只读分析\n\n1  选择已安装的应用\n2  对比工作区里的项目\n\n输入编号，或拖入文件和文件夹。"
        );
        let Some(choice) = input() else {
            return ExitCode::SUCCESS;
        };
        match choice.as_str() {
            "1" => {
                let programs = catalog::programs(&Apps::load());
                print_catalog(&programs.into());
                println!("输入应用编号或名称");
                let Some(query) = input() else {
                    return ExitCode::SUCCESS;
                };
                args.extend(["app".to_string(), query])
            }
            "2" => {
                println!("输入工作区路径");
                let Some(root) = input() else {
                    return ExitCode::SUCCESS;
                };
                args.extend(["workspace".to_owned(), root])
            }
            _ => args.push(choice),
        }
    }
    if args.is_empty() || args.iter().any(|s| s == "--help" || s == "-h") {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    if args[0] == "--version" {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let summary = args.iter().any(|s| s == "--summary");
    let json = summary || args.iter().any(|s| s == "--json");
    let html = args.iter().any(|s| s == "--html");
    if html && json {
        eprintln!("请在 --html、--json、--summary 中选择一种格式");
        return ExitCode::from(2);
    }
    let pause = terminal && (interactive || args.len() == 1) && !json && !html;
    if pause {
        println!("正在检查文件和引用关系…")
    }
    let code = match run(args) {
        Ok(v) => {
            if html {
                if write_page(&mut io::stdout().lock(), &v).is_err() {
                    return ExitCode::FAILURE;
                }
            } else if json {
                let data = if summary { graph::summary(v) } else { v };
                if serde_json::to_writer(io::stdout().lock(), &data).is_err()
                    || io::stdout().write_all(b"\n").is_err()
                {
                    return ExitCode::FAILURE;
                }
            } else {
                render(&v);
                if pause && v["mode"] != "file" && v["mode"] != "apps" {
                    println!("\n输入 H 在当前目录保存网页报告，或按回车退出。");
                    if input().is_some_and(|s| s.eq_ignore_ascii_case("h")) {
                        let name = format!(
                            "TraceLeaf-{}.html",
                            std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .unwrap_or_default()
                                .as_secs()
                        );
                        match fs::File::create_new(&name).and_then(|mut f| write_page(&mut f, &v)) {
                            Ok(()) => println!(
                                "已保存  {}",
                                env::current_dir().unwrap_or_default().join(name).display()
                            ),
                            Err(e) => {
                                eprintln!("报告保存失败。请检查当前目录是否可写。{e}");
                                return ExitCode::FAILURE;
                            }
                        }
                    } else {
                        return ExitCode::SUCCESS;
                    }
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("分析失败 · {e}");
            ExitCode::from(2)
        }
    };
    if pause {
        println!("\n按回车退出。");
        let _ = io::stdin().read_line(&mut String::new());
    }
    code
}
fn write_page(w: &mut impl Write, v: &Value) -> io::Result<()> {
    let data = serde_json::to_string(v)?
        .replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026");
    let (head, tail) = include_str!("report.html")
        .split_once("/*TRACELEAF_DATA*/")
        .unwrap();
    w.write_all(head.as_bytes())?;
    w.write_all(data.as_bytes())?;
    w.write_all(tail.as_bytes())
}
