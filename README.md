# AI Cleaner

面向 macOS 与 Windows 的 AI 应用安全卸载、生态清理与归档恢复工具（Tauri v2 + Rust），同时提供**免下载客户端**的 GitHub Pages 在线档案与官方 Agent Skill。

---

## 1. 无需下载客户端（GitHub Pages + Agent Skill）

直接打开网页或让本机 AI Coding Agent 拉取最新跨平台生态档案，即可完成只读体检、统一归档卸载、跨 Agent 注入清理与安全回滚：

- **在线档案与提示词工作台**：https://down1982.github.io/ai-cleaner/
- **统一跨平台云端档案（v2 JSON）**：https://down1982.github.io/ai-cleaner-rules/v2/dossiers/latest.json
- **Agent 导航索引（`llms.txt`）**：https://down1982.github.io/ai-cleaner/llms.txt
- **安装官方 `ai-cleaner` Agent Skill**（兼容 Codex / Claude Code / Antigravity）：

```bash
mkdir -p ~/.agents/skills/ai-cleaner && \
  curl -fsSL https://down1982.github.io/ai-cleaner/skill/SKILL.md -o ~/.agents/skills/ai-cleaner/SKILL.md
```

---

## 2. macOS 与 Windows 客户端（`tauri-app` · Tauri v2 + Rust）

核心桌面端与 CLI 统一收敛在 [`tauri-app/`](tauri-app/)（已移除旧版 Python v0.2.2 代码与打包流程）：

- **跨目录统一归档（`schema: 2` + SHA-256 校验）**：不管原文件位于系统何处，先停止进程与后台驻留项，再统一按 `originalPath` 映射归档至自有目录（macOS：`~/Library/Application Support/AI Cleaner/Backups/`；Windows：`%LOCALAPPDATA%\AI Cleaner\Backups\`），逐文件校验 SHA-256 后再清理。
- **macOS 8 大 AI 生态深度支持与一次性授权**：原生覆盖 `orca`、`codex`、`claude`、`cursor`、`windsurf`、`openclaw`、`opencode`、`antigravity`；支持外科手术式修补 `~/.codex/hooks.json`、`~/.codex/config.toml`、`~/.claude/settings.json`、`~/.gemini/config/hooks.json`，并自动跳过含 `.git` 的工作区与凭据文件；安装时一次授权 `com.eyelocal.aicleaner.helper` 即可持续复用。
- **Windows MSIX / Win32 / npm 支持**：支持本机注册表与当前用户 MSIX 包识别卸载、签名规则云端更新（`ai-cleaner-rules` v1）与隔离恢复。详见 [`tauri-app/README.md`](tauri-app/README.md) 与 [GitHub Releases](https://github.com/down1982/ai-cleaner/releases)。
- **`ai-cleaner-cli` 常用命令（macOS）**：

```bash
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" helper-status
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" scan orca
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" export-sessions orca --out ~/Downloads/orca-sessions.zip --stop-first
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" uninstall-and-clean orca --confirm
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" list-backups
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" verify <归档.zip>
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" restore <归档.zip> [--only hooks.json] [--in-place --confirm]
```

---

## 3. 本地测试与构建

```bash
# Rust 桌面端与 CLI 单元测试 + 编译
cd tauri-app/src-tauri
cargo test --locked
cargo build --release --locked --bins

# 生成 GitHub Pages 档案 JSON / Markdown / Skill 镜像
node scripts/build-site-data.mjs
```
