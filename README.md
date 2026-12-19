<p align="center"><img src="docs/assets/cover.svg" alt="TraceLeaf · 删之前，先看谁还在用" width="100%"></p>

<p align="center">
  <a href="https://github.com/wyne888/TraceLeaf/releases/latest"><img alt="GitHub release" src="https://img.shields.io/github/v/release/wyne888/TraceLeaf?style=flat-square&label=Windows%20x64&color=136e5c"></a>
  <a href="https://github.com/wyne888/TraceLeaf/actions/workflows/windows.yml"><img alt="Windows CI" src="https://github.com/wyne888/TraceLeaf/actions/workflows/windows.yml/badge.svg"></a>
  <a href="docs/experiments.md"><img alt="v0.3.0 executable, 614 KiB" src="https://img.shields.io/badge/v0.3.0-614%20KiB-2c655c?style=flat-square"></a>
  <a href="https://github.com/wyne888/TraceLeaf/issues"><img alt="Issues" src="https://img.shields.io/github/issues/wyne888/TraceLeaf?style=flat-square&color=976800"></a>
</p>

<p align="center">
  <strong><a href="https://github.com/wyne888/TraceLeaf/releases/latest/download/traceleaf.exe">下载 Windows 版</a></strong>　·　
  <strong><a href="https://wyne888.github.io/TraceLeaf/">在线试算</a></strong>　·　
  <a href="README.en.md">English</a>　·　
  <a href="https://github.com/wyne888/TraceLeaf/issues/new/choose">提交误判</a>
</p>

**TraceLeaf 帮你在删除 Windows 应用或开发项目之前，查清文件归属、哪些项目还在引用它，以及可能腾出多少空间。** 单个 EXE，无需安装，不常驻后台。分析在本机完成，没有删除命令。

一个 Agent 创建的项目可能只占几百 MB，另外装的数据库却留在别的盘。我们还遇到过相反的情况：一个看起来占了 365 MiB 的文件，有四个路径指向同一份数据。只删除其中一个，预计释放 **0 B**。

## 先试试这四个目录

[打开在线报告](https://wyne888.github.io/TraceLeaf/)，试着勾选项目 A、B、C。只要还有一个项目需要共享工具，报告就会告诉你应该保留它的原因。示例来自真实扫描，目录和文件名已隐去。网页不访问你的磁盘。

[![工作区报告中，三个项目共同引用一个工具目录。打开试算](docs/assets/workspace.png)](https://wyne888.github.io/TraceLeaf/)

## 在自己的电脑上使用

1. [下载 traceleaf.exe](https://github.com/wyne888/TraceLeaf/releases/latest/download/traceleaf.exe)，双击打开。当前界面为中文，适用于 Windows x64。
2. 输入 **1** 选择已安装的应用，或输入 **2** 分析工作区。也可以直接把文件或目录拖到程序图标上。
3. 查看结果。分析目录后按 **H**，在当前目录保存可离线打开的网页报告。

想先检查下载？[版本页](https://github.com/wyne888/TraceLeaf/releases/latest)提供 SHA-256 校验值。公开版没有代码签名。生成的报告可能包含账户名、路径和依赖名称，请勿原样发到公开 Issue。

<details>
<summary><strong>看一份真实的应用报告 · 7-Zip</strong></summary>

安装目录中有 106 个文件。TraceLeaf 展示了顶层 6 个程序和组件的用途、普通依赖和按需加载依赖。[下载可展开的报告](https://github.com/wyne888/TraceLeaf/releases/download/v0.3.0/7-Zip-report.html)

![7-Zip 应用分析页面](docs/assets/report.png)

</details>

## 选一个问题开始查

| 你想知道什么 | 怎么查 |
|---|---|
| 这个文件是谁装的？ | 查看软件登记、安装清单、最近的项目或包清单。不同证据分开列出 |
| 删掉这个项目，其他项目会受影响吗？ | 分析项目所在的工作区，在报告里勾选一个或多个目录 |
| 为什么删除文件后空间没变？ | 查看硬链接数和目录外是否还留有同一份数据 |
| Agent 给项目装了哪些工具？ | 检查 pnpm、Python、PlatformIO、Android 和构建脚本中的路径线索 |
| 可以让 Agent 直接读结果吗？ | 用 `--summary` 取精简 JSON，必要时再用 `--json` 查完整证据 |

### 命令行

在 PowerShell 中进入程序所在目录。先用 `apps` 查本机可以识别的应用，下面以装有 7-Zip 的电脑为例。

```powershell
.\traceleaf.exe apps
.\traceleaf.exe app 7-Zip
.\traceleaf.exe file "$env:ProgramFiles\7-Zip\7zFM.exe"
.\traceleaf.exe project . --summary
```

[所有参数和输出字段](docs/guide.md)　·　[构建与复测](CONTRIBUTING.md)　·　[如何计算删除影响](docs/model.md)

## 实测结果和我们没做好的地方

| 真实检查 | 结果 |
|---|---|
| 23 个工作区目录，92,801 个文件 | 文件数和路径字节数与独立遍历一致 |
| 4 个目录的 16 种选择 | 试算结果和穷举结果全部一致 |
| 预留的 4 款应用 | 3 款找到正确目录，NVIDIA App 漏报 |
| WorkBuddy 的 141 个清单文件 | 独立脚本逐一校验内容，程序逐项匹配路径 |

[实验日志](docs/experiments.md)记录了首次测试、修复后的回归和没参与调试的新应用。**没找到引用，不代表可以放心删除。** 动态加载、工作区外的引用、未覆盖的配置格式都可能造成遗漏。请用软件自己的卸载程序移除应用。

## 最有帮助的贡献，是一个反例

如果它把共享文件认成专属文件、漏掉了依赖，或者有一句话让你不敢做决定，欢迎[告诉我们](https://github.com/wyne888/TraceLeaf/issues/new/choose)。只需说明实际情况、工具说了什么、你是怎样核对的。中文和英文都可以。

[参与方式](CONTRIBUTING.md)　·　[版本记录](CHANGELOG.md)　·　[安全与隐私](SECURITY.md)　·　[第三方声明](THIRD-PARTY-NOTICES.md)

项目已公开，暂未指定项目许可证。
