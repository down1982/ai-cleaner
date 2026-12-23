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

同一可执行文件提供两个入口。执行 `mcp` 启动只读 stdio 服务，调用 `list_installed_ai_apps` 时传入 `include_all: true` 可查看全部应用。通过 SSH 操作时，可先用 `list-apps --json` 取得完整 ID，再用 `scan` 核对位置、进程和后台任务。涉及写入时使用完整 ID，模糊匹配只能预览。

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
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" uninstall-and-clean "<安装 ID>" --dry-run --json
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" uninstall-and-clean "<安装 ID>" --confirm --plan-token "<预览令牌>" --json
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" list-backups [--json]
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" verify <归档.zip>
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" restore <归档.zip> [--only hooks.json] [--in-place --confirm]
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" mcp   # 启动只读 Stdio MCP Server（6 工具）
```

应用已卸载时，用 `scan-leftovers <profile>` 复查，确认范围后再用 `clean-leftovers <profile> --confirm`。除已有 AI 应用外，还支持 `obs-studio`、`epic-games-launcher`、`t3-code`、`kirocrew`、`videofusion`、`pycharm`、`datagrip` 和 `dbeaver`。用 `restore <归档.zip> --out <新目录>` 试恢复。原位恢复需要 `--in-place --confirm`，会先备份。

GarageBand 仅允许从标准应用目录移入废纸篓。Unity Editor 仅处理识别出的单一版本目录。两者均保留个人数据和共享服务，系统拒绝移动时停止。

### 一键卸载

通过 `list-apps --json` 获取安装 ID。一次可传多个完整 ID，单个安装可绑定预览令牌。整批先核对身份，再逐项执行。中途失败时停止，已完成的独立应用不自动回滚。以重新扫描的清单和每个应用的回执为准。

- macOS 会请求应用正常退出，核对专属启动项、命令入口、正在使用的文件和外部引用。应用包及独占组件移到 `~/Library/Application Support/AI Cleaner/Quarantine/` 的私有子目录。每次的 `manifest.json` 将隔离文件对应到原路径。需要还原时先核对原位置为空，按清单移回。普通专属数据由已校验的 ZIP 保护，隔离和备份都占用磁盘空间。共享运行时、个人工程及无法确认归属的内容保留。
- Windows 的命令行卸载调用对应包管理器。Claude Code 支持核对 WinGet 便携包、Scoop、npm、Yarn Classic、pnpm 旧布局及 v11 隔离目录、Bun。系统和用户范围分别核对，缓存、存储池、重复入口不作为独立安装。缺少管理器、来源冲突或无法定位原安装时只读。官方独立版支持识别与备份。
- 回归入口在 `tauri-app/scripts/qa/`。在隔离目录用 `macos-oneclick.py` 验证真实用户域启动项和失败回滚。用 `windows-managed.ps1` 验证真实管理器的离线样本。两者都要求传入临时目录和待测 CLI，避免使用个人项目作为测试数据。

Windows 下用以下证据区分同名安装。

| 来源 | 识别与卸载条件 |
| --- | --- |
| [原生安装](https://code.claude.com/docs/en/setup) | 即使不在 PATH，也核对 `.local\bin\claude.exe` 和 `.local\share\claude\versions`。链接或文件内容与版本匹配时可识别，保留手动卸载。 |
| [WinGet](https://learn.microsoft.com/en-us/windows/package-manager/winget/uninstall) | 核对 `Anthropic.ClaudeCode` 的便携包文件、注册表与安装范围，合并同一安装的链接。查不到唯一匹配项时不调用管理器。 |
| [Scoop](https://github.com/ScoopInstaller/Main/blob/master/bucket/claude-code.json) | 按用户或全局根目录核对当前版本、安装清单和 shim 目标。仅调用已定位的 Scoop，保留 persist。 |
| npm 和 [Yarn Classic](https://classic.yarnpkg.com/lang/en/docs/cli/global/) | 分别核对 npm prefix 和 Yarn 全局目录。Yarn 的 bin 位置与存放全局包的位置可独立指定。 |
| [pnpm](https://pnpm.io/global-packages) | 核对 `global\node_modules`、数字版本目录和 `global\v11\<分组>\node_modules`。按全局清单识别直接依赖，按真实目录去重。 |
| [Bun](https://bun.com/docs/runtime/bunfig) | 核对 `BUN_INSTALL_GLOBAL_DIR`、用户级 `install.globalDir`、`BUN_INSTALL` 和默认目录，无法验证实际目标时保留只读。 |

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
