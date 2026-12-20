# AI Cleaner · Agent 与技术参考

本文档供 AI Coding Agent（Codex / Claude Code / Antigravity）与维护者查阅，集中存放免下载端点、CLI 完整命令、架构安全边界及本地构建发布约定。

---

## 1. 在线端点与 Agent Skill 安装

直接让本机 AI Coding Agent 拉取最新跨平台生态档案，无需下载桌面端即可完成只读体检、统一归档卸载、跨 Agent 注入清理与安全回滚：

- **在线暗黑工作台与首页**：[https://down1982.github.io/ai-cleaner/](https://down1982.github.io/ai-cleaner/)
- **工作台直达链接格式**：`https://down1982.github.io/ai-cleaner/?app=<id>&os=<macos|windows>&mode=<full|audit|backup|restore>`（自定义应用支持 `?app=custom&os=...&name=<应用名>`）
- **统一跨平台云端档案（v2 JSON）**：[https://down1982.github.io/ai-cleaner-rules/v2/dossiers/latest.json](https://down1982.github.io/ai-cleaner-rules/v2/dossiers/latest.json)
- **v2 清单索引**：[https://down1982.github.io/ai-cleaner-rules/v2/dossiers/manifest.json](https://down1982.github.io/ai-cleaner-rules/v2/dossiers/manifest.json)
- **Agent 导航索引（`llms.txt`）**：[https://down1982.github.io/ai-cleaner/llms.txt](https://down1982.github.io/ai-cleaner/llms.txt)
- **官方 Skill 源文件**：[`skills/ai-cleaner/SKILL.md`](skills/ai-cleaner/SKILL.md)

### 安装官方 `ai-cleaner` Agent Skill

**macOS / Linux**：

```bash
mkdir -p ~/.agents/skills/ai-cleaner && \
  curl -fsSL https://down1982.github.io/ai-cleaner/skill/SKILL.md -o ~/.agents/skills/ai-cleaner/SKILL.md
```

**Windows (PowerShell)**：

```powershell
mkdir -Force "$HOME\.agents\skills\ai-cleaner" | Out-Null
irm "https://down1982.github.io/ai-cleaner/skill/SKILL.md" -OutFile "$HOME\.agents\skills\ai-cleaner\SKILL.md"
```

---

## 2. 架构与安全红线

核心桌面端与 CLI 统一收敛在 [`tauri-app/`](tauri-app/)（Tauri v2 + Rust；已退役旧版 Python v0.2.2 代码与 PyInstaller 打包脚本）：

- **跨目录统一归档（`schema: 2` + SHA-256 校验）**：不管原文件位于系统何处，先停止进程与后台驻留项，再统一按 `originalPath` 映射归档至自有目录（macOS：`~/Library/Application Support/AI Cleaner/Backups/`；Windows：`%LOCALAPPDATA%\AI Cleaner\Backups\`），逐文件校验 SHA-256 后再清理。
- **macOS 8 大 AI 生态深度支持与一次性授权**：原生覆盖 `orca`、`codex`、`claude`、`cursor`、`windsurf`、`openclaw`、`opencode`、`antigravity`；支持外科手术式修补 `~/.codex/hooks.json`、`~/.codex/config.toml`、`~/.claude/settings.json`、`~/.gemini/config/hooks.json`；安装时一次授权特权助手 `com.eyelocal.aicleaner.helper` 即可持续复用。
- **防误删保护红线**：自动跳过包含 `.git` 的用户代码仓库/worktree、个人独立代理脚本及非目标应用的共享配置目录和凭据文件。
- **Windows MSIX / Win32 / npm 支持**：支持本机注册表与当前用户 MSIX 包识别卸载、`ai-cleaner-rules` v1 Ed25519 签名规则云端更新与隔离恢复。详见 [`tauri-app/README.md`](tauri-app/README.md)。

---

## 3. `ai-cleaner-cli` 完整命令参考（macOS）

```bash
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" helper-status
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" list-apps [--ai] [--json]
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" audit [--json]
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" scan-models [--json]
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" scan-shared [--json]
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" scan <app>
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" scan-in-app <app> [--json]
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" clean-in-app <app> [--categories cache,runtime] [--skip-cache-backup] [--confirm] [--json]
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" export-sessions orca --out ~/Downloads/orca-sessions.zip --stop-first
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" uninstall-and-clean orca --confirm
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" list-backups [--json]
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" verify <归档.zip>
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" restore <归档.zip> [--only hooks.json] [--in-place --confirm]
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" mcp   # 启动只读 Stdio MCP Server（6 工具）
```

> 离线残留画像扫描与清理还支持 `scan-leftovers <profile>` 与 `clean-leftovers <profile> --confirm`；原位覆盖恢复（`--in-place`）必须显式附带 `--confirm` 且会自动创建防误删备份。

---

## 4. 本地测试、构建与站点发布约定

```bash
# Rust 桌面端与 CLI 单元测试 + 编译
cd tauri-app/src-tauri
cargo test --locked
cargo build --release --locked --bins

# 生成 GitHub Pages 档案 JSON / Markdown / Skill 镜像
node scripts/build-site-data.mjs
```

- **Pages 前端约定**：`site/index.html` 严格保持 4 个 `<button>`（`#btn-lang`、`#btn-theme`、`#btn-go`、`#btn-copy-skill`）与 0 个 `<select>`，`site/workbench.html` 控制在 `<= 10` 个按钮（当前 7 个）；通过 `site/prefs.js` 持久化中/英语言与明/暗主题，所有资源引用使用相对路径（`./...`）。
- **CI / CD 工作流**：
  - [`.github/workflows/macos.yml`](.github/workflows/macos.yml)：macOS 测试、打包 `.dmg` 与 CLI 归档。
  - [`.github/workflows/windows.yml`](.github/workflows/windows.yml)：Windows Rust 单元测试、构建与便携 ZIP 打包。
  - [`.github/workflows/pages.yml`](.github/workflows/pages.yml)：监听 `main` 分支部署 `site/` 至 GitHub Pages。
