# 欢迎来纠错 · Contributing

**一条能独立核对的反例，比单独报一个分数更有帮助。** 中文或英文都可以。先到 [Issues](https://github.com/wyne888/TraceLeaf/issues/new/choose) 选择误判、建议或使用问题。

## 不写代码也能参与

1. 选一个真实应用或项目。记录 TraceLeaf 版本、Windows 版本和应用版本。
2. 先用独立证据判断一个文件的用途，比如程序官方安装清单、脚本中的路径或 Windows 的硬链接列表。
3. 再运行 TraceLeaf，比较差异。写明工具的结论、你的依据、如果照这个结论操作可能影响什么。
4. 只提交脱敏的小片段。用「项目 A」「共享工具」替代私人目录。**不需要删除文件、关闭安全防护或上传原始报告。**

## 本地构建

需要 Windows x64、Rust stable MSVC、Visual Studio 的 C++ 桌面生成工具及 Windows SDK。测试脚本使用 PowerShell 7。

```powershell
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
.\scripts\package.ps1
.\dist\traceleaf.exe --version
```

发布脚本启用静态 C 运行库、重映射构建路径并输出 SHA-256。成品在 `dist`，编译目录在 `target`。测试读取本仓库的实际源码和刚构建的二进制。

## 选一个没参与过开发的程序

```powershell
.\tests\compare-imports.ps1 -Exe .\dist\traceleaf.exe -Binary "$env:WINDIR\System32\notepad.exe"
.\tests\measure.ps1 -Exe .\dist\traceleaf.exe -Directory .\src -Runs 5
```

第一个脚本使用 MSVC DUMPBIN 独立比较普通与延迟加载依赖，可传单个文件或只检查指定目录第一层的 EXE 和 DLL。若找不到微软工具，传入 `-Dumpbin` 指定路径。非英文输出或无法解析的文件会作为未核实项报出。第二个脚本仅在本机测量，输出到控制台。

## 我们如何评审修改

先确定要优化的目标和不能受损的对象。优先改善通用证据，无法确定时明确显示未知。不要为某个应用、路径或测试答案硬编码归属。固定样本与判定规则，独立取证之后才运行工具。看过答案的样本只用于回归。

请同时给出覆盖变化、反例、耗时、内存或二进制体积的代价。涉及文案时，说明用户看完要做什么决定。项目当前没有指定许可证，建议先在 Issue 里讨论变更。

## English

A useful report includes a real application, version, expected relationship, independently verified evidence and the observed result. Redact private paths. Please do not upload raw scan reports or delete anything to prove a point.

Use the PowerShell commands above to build on Windows x64. Prefer general evidence over app-specific exceptions. Report regressions, unknowns and resource costs, and keep new validation cases separate from previous fixes. Please discuss proposed changes in an issue first.
