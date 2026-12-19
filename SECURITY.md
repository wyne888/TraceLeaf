# 安全与隐私 · Security

TraceLeaf 的分析模式只读。它读取本地文件元数据、部分清单或脚本、应用登记和程序导入表。可选的 `--agents` 会检查 Codex 项目路径和 CodeGraph 登记。它不运行被检查的项目，也不包含删除命令。

报告和 JSON 可能包含个人目录、项目名称及本地包名。不要将原始报告、环境配置、令牌、会话或私人文档上传到 Issue。公开示例只使用经过筛选的数据。下载请使用本仓库 Releases，核对同版本 SHA-256。

若发现可能暴露私人数据或破坏文件的缺陷，请使用 [GitHub 私密报告](https://github.com/wyne888/TraceLeaf/security/advisories/new)。若该入口不可用，请仅发布不含敏感细节的联系请求。

Please report sensitive issues through [private vulnerability reporting](https://github.com/wyne888/TraceLeaf/security/advisories/new). Keep credentials, raw reports, private documents and reproduction details out of public issues.
