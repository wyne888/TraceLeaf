# 使用指南

[返回首页](../README.md) · [Windows 下载](https://github.com/wyne888/TraceLeaf/releases/latest) · [在线试算](https://wyne888.github.io/TraceLeaf/)

## 先看一个文件

在 PowerShell 中进入程序目录。系统记事本可用于检查硬链接。不同 Windows 版本的结果可能不同。

```powershell
.\traceleaf.exe file "$env:WINDIR\System32\notepad.exe"
```

如果同一份数据还有其他路径，删除一个路径通常不会腾出文件本身占用的空间。看到系统路径请保留。判断文件归属时，先看是否有安装清单列出该相对路径，其次看登记目录、图标位置和附近的项目清单。

## 查应用

```powershell
.\traceleaf.exe apps
.\traceleaf.exe app 7-Zip
.\traceleaf.exe app 7-Zip --html > "$env:TEMP\TraceLeaf-app.html"
```

名称不唯一时会列出匹配项。可以用编号代替名称，软件变动后需要重新看编号。列表仅包含能定位到本地目录的应用。没有登记的便携程序可直接用文件路径分析。

报告的文件说明来自程序自身。第一层最多读取 48 个 EXE 和 DLL 的依赖表。文件模式对一个 DLL 反向检查最多 48 个相邻 EXE。程序可能运行后才决定加载哪些文件。没有列出的组件也可能有用。

## 删除项目前检查影响

在几个项目共同的父目录下执行，建议使用 PowerShell 7 并将输出放在扫描范围外。

```powershell
$tool = Read-Host '输入 traceleaf.exe 的完整路径'
& $tool workspace . --html > "$env:TEMP\TraceLeaf-workspace.html"
```

每个一级子目录作为一个对象。根目录散放的文件只计数量和大小。在网页中勾选准备移除的目录。报告会沿着已识别的引用检查保留项目。页面里的「清空选择」只取消勾选。

如果报告建议保留，先展开引用来源。检查调用脚本是否仍会运行。目录外的工具和个人资料不计入单个项目的释放量。

## 给 Agent 一份小报告

| 命令或选项 | 适用场景 |
|---|---|
| `project PATH` | 只检查所选项目 |
| `--peer PATH` | 指定一个独立项目作为对照，可重复 |
| `--workspace PATH` | 用一个目录的一级子目录作对照，跳过重叠目录、点号开头的目录和 node_modules |
| `--agents` | 查看当前用户 CodeGraph 登记和 Codex 的项目路径，不需要会话正文 |
| `--measure PATH` | 另行测量已发现且不与项目重叠的外部引用目录 |
| `--fast` | 只计路径大小，不估计实际释放量 |
| `--json` | 输出关系和证据；适合本地程序处理 |
| `--summary` | 限制重点列表长度至 6 项，另保留总数 |
| `--html` | 为应用、目录或工作区生成独立网页 |

```powershell
.\traceleaf.exe project . --summary
.\traceleaf.exe workspace . --json | ConvertFrom-Json
.\traceleaf.exe --help
```

### 看懂关键字段

- `path_bytes` 逐路径相加。硬链接可能重复计数。
- `unique_bytes` 对核实到文件身份的数据去重。`allocated_bytes` 读取文件系统分配量。
- `all_paths_removed_estimate` 假定整个目录被移除，包含源码、数据和个人文件。结果为空或不存在时，不应当作零。
- `incoming` 给出其他目录对目标的引用，`review` 给出待核对项目。工作区的 `project_edges` 是一级目录间的有向关系，数字为 `reports` 中从 0 开始的下标。
- `warnings`、`skipped`、`registry_skips` 和 `unmeasured_files` 反映覆盖缺口。正常返回也可能包含未读项。

单份文本最多 512 KiB。普通项目清单和脚本有数量上限。跳过重解析点、离线文件和不可读路径。输出可能包含路径或包名。公开反馈前请看[隐私说明](../SECURITY.md)。
