<p align="center"><img src="docs/assets/cover.svg" alt="TraceLeaf | See what still depends on a file before you remove it" width="100%"></p>

<p align="center">
  <a href="https://github.com/wyne888/TraceLeaf/releases/latest"><img alt="GitHub release" src="https://img.shields.io/github/v/release/wyne888/TraceLeaf?style=flat-square&label=Windows%20x64&color=136e5c"></a>
  <a href="https://github.com/wyne888/TraceLeaf/actions/workflows/windows.yml"><img alt="Windows CI" src="https://github.com/wyne888/TraceLeaf/actions/workflows/windows.yml/badge.svg"></a>
  <a href="docs/experiments.md"><img alt="v0.3.0 executable, 614 KiB" src="https://img.shields.io/badge/v0.3.0-614%20KiB-2c655c?style=flat-square"></a>
  <a href="https://github.com/wyne888/TraceLeaf/issues"><img alt="Issues" src="https://img.shields.io/github/issues/wyne888/TraceLeaf?style=flat-square&color=976800"></a>
</p>

<p align="center">
  <strong><a href="https://github.com/wyne888/TraceLeaf/releases/latest/download/traceleaf.exe">Download for Windows</a></strong> ·
  <a href="https://wyne888.github.io/TraceLeaf/">Try the interactive report</a> ·
  <a href="README.md">简体中文</a> ·
  <a href="https://github.com/wyne888/TraceLeaf/issues/new/choose">Report a mistake</a>
</p>

# See what still depends on a file before you remove it

TraceLeaf is a portable Windows analyzer written in Rust. It checks which applications or projects reference a path, finds shared files and estimates the space tied to a directory. It runs locally, with no background service or delete command. **The current console and reports use Simplified Chinese.**

## Try it without installing anything

The [interactive report](https://wyne888.github.io/TraceLeaf/) uses four anonymized folders from a real scan. Three projects reference one common tool. Select the projects one by one to see when that tool stops being needed by the remaining projects. The page does not read your local files.

[![Removal preview for three projects sharing a tool](docs/assets/workspace.png)](https://wyne888.github.io/TraceLeaf/)

## Run it on Windows x64

Download [traceleaf.exe](https://github.com/wyne888/TraceLeaf/releases/latest/download/traceleaf.exe). The binary is unsigned. Compare `Get-FileHash .\traceleaf.exe` with the checksum on the [release page](https://github.com/wyne888/TraceLeaf/releases/latest).

Double-click the executable and enter **1** to select an application or **2** to scan a workspace. You can also drop a file or folder onto the executable. Press **H** after a directory scan to save a standalone HTML report.

```powershell
.\traceleaf.exe apps
.\traceleaf.exe app 7-Zip
.\traceleaf.exe file "$env:ProgramFiles\7-Zip\7zFM.exe" --json
.\traceleaf.exe project . --summary
.\traceleaf.exe workspace . --html > "$env:TEMP\TraceLeaf.html"
```

Replace 7-Zip with an application listed on your PC. A workspace scan compares immediate subdirectories. A project scan accepts repeated `--peer PATH` parameters. Add `--fast` to skip hard-link accounting, or `--agents` to check Codex and CodeGraph project registrations. JSON field names are in English. Some values are in Chinese.

## What the evidence means

- **Attribution** combines Windows registration, file lists and nearby package manifests. A path within an installation is weaker evidence than an exact manifest entry.
- **Dependencies** include ordinary and delay-loaded Windows imports, project manifests and literal paths in supported scripts. Runtime loading and projects outside the scan can still be missed.
- **Space** is estimated from allocated file sizes. If a hard link survives elsewhere, removing one name frees no file data. Never treat an estimate as permission to delete files.

On a real workspace, 23 folder counts and byte totals matched an independent traversal. One held-out set located 3 of 4 applications. NVIDIA App registered an installer directory, and TraceLeaf missed the application root. See the [experiment log](docs/experiments.md) for limitations and [the model](docs/model.md) for the precise guarantee.

## Help test a new case

[Report a false positive, missed dependency or unclear message](https://github.com/wyne888/TraceLeaf/issues/new/choose). Include your version, the expected relationship, what the tool reported and how you checked it. Please redact paths, names and private data. Reports stay on your machine unless you share them.

Build on Windows with the Rust MSVC toolchain using `cargo build --release --locked`. Run `cargo test --locked` and see [contributing](CONTRIBUTING.md) for comparison scripts. This public repository currently has no project license. [Third-party notices](THIRD-PARTY-NOTICES.md) apply only to the listed dependencies.
