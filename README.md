# AI Cleaner

给 AI 生态做减法：面向 macOS、Windows 与 Linux 的 AI 应用安全卸载、生态清理与归档恢复工具（Tauri v2 + Rust）。

## 快速入口

- **在线使用（免下载）**：[https://down1982.github.io/ai-cleaner/](https://down1982.github.io/ai-cleaner/) — 选定应用即可复制安全卸载、只读体检、打包归档或恢复提示词，或一键安装 Agent Skill
- **桌面客户端与 CLI**：前往 [GitHub Releases](https://github.com/down1982/ai-cleaner/releases) 获取 macOS（.dmg）、Windows（安装程序与便携版）、Linux（.deb / .AppImage）安装包，桌面端说明见 [`tauri-app/README.md`](tauri-app/README.md)

## 核心能力

- **跨目录统一归档**：先停止进程与后台驻留项，再将分散残留统一按 `originalPath` 映射归档至自有目录并逐文件校验 SHA-256，支持验真与隔离/原位回滚恢复
- **39 款 AI 应用生态深扫与自定义目标**：原生覆盖主流 AI IDE、CLI 与桌面助手，外科手术式剥离跨 Agent 注入（Skills / Hooks / 配置），严格保护含 `.git` 工作区与凭据文件
- **四位一体协同**：桌面 GUI / `ai-cleaner-cli` / 在线提示词工作台 / 官方 Agent Skill 共享同一套安全边界与归档规范

## 更多文档

完整 CLI 命令参考、云端档案 JSON / `llms.txt` 端点、Agent Skill 安装、技术架构红线及本地测试构建步骤请见 **[AGENT.md](AGENT.md)**。
