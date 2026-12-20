---
name: ai-cleaner
description: AI Cleaner 本地 AI 应用深度体检、安全归档卸载与恢复回滚技能。当用户要求彻底卸载、清理残留、导出会话或安全恢复（restore）Orca、Codex、Claude、Antigravity、Cursor、Windsurf、OpenClaw、OpenCode 等 AI 客户端或 CLI 时使用；强制执行先停进程、先统一归档并校验 SHA-256 至 AI Cleaner 自有目录、外科手术修补跨 Agent 注入配置、保护 Git 工作区与凭据、零残留核验。
---

# AI Cleaner · AI 应用安全清理、归档与恢复工作流

## 1. 先拉取最新统一生态档案（单一事实源）

在扫描或删除任何本地文件之前，优先读取最新云端档案：

1. **统一跨平台档案（首选）**：`https://down1982.github.io/ai-cleaner-rules/v2/dossiers/latest.json`
2. **备用镜像（GitHub Pages）**：`https://down1982.github.io/ai-cleaner/data/dossiers.json`
3. **指定应用完整提示词/档案**：`https://down1982.github.io/ai-cleaner/prompts/<app-id>.md`（未命中目录则参考 `https://down1982.github.io/ai-cleaner/prompts/universal.md`）

> 若当前环境离线或无网络访问权限，跳过联网请求并按以下安全规范与常见路径（macOS `~/Library/Application Support/`、`~/.codex`、`~/.claude`、`~/.gemini`、`~/.agents/skills`；Windows `%APPDATA%`、`%LOCALAPPDATA%`、`%USERPROFILE%`）完成实测扫描。

---

## 2. 优先检查本机是否已安装 AI Cleaner CLI

- **macOS**：检查 `/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli` 是否存在。
  - 如有，优先使用原生 CLI 执行经单元测试与 SHA-256 校验的操作（已支持 8 大 AI 生态：`orca`、`codex`、`claude`、`cursor`、`windsurf`、`openclaw`、`opencode`、`antigravity`）：
    - `ai-cleaner-cli helper-status`（检查特权助手授权状态）
    - `ai-cleaner-cli audit --json` / `ai-cleaner-cli list-apps --ai --json`（全机 AI 生态体检与孤儿残留扫描）
    - `ai-cleaner-cli scan-models --json` / `ai-cleaner-cli scan-shared --json`（本地大模型权重与跨 Agent Skills/MCP/Hooks 体检）
    - `ai-cleaner-cli scan <app>` / `ai-cleaner-cli scan-in-app <app> --json` / `ai-cleaner-cli scan-leftovers <profile>`
    - `ai-cleaner-cli clean-in-app <app> [--categories cache,runtime] [--confirm]`（不带 `--confirm` 时仅输出 dry-run 计划）
    - `ai-cleaner-cli export-sessions <app> --out <zip> --stop-first`
    - `ai-cleaner-cli uninstall-and-clean <app> --confirm`
    - `ai-cleaner-cli list-backups --json` / `ai-cleaner-cli verify <zip>`
    - `ai-cleaner-cli restore <zip> [--out <dir>] [--only <filter>] [--in-place --confirm]`
    - `ai-cleaner-cli mcp`（标准只读 Stdio MCP Server，暴露 6 个只读体检与验真工具）

若本机尚未安装 AI Cleaner 客户端，**无需下载客户端**，直接由本 Agent 按第 3 节与第 4 节铁律手工完成全流程。

---

## 3. 安全卸载六条铁律（无桌面端时由 Agent 原生执行）

1. **只读盘点与保护红线确认（不得提前删任何文件）**：
   - 识别当前操作系统（macOS / Windows）。
   - 排查主程序 / `npm` / `MSIX`、后台进程、`LaunchAgents` / `LaunchDaemons` / 计划任务、本地会话库、数据缓存、CLI 软链、以及跨 Agent 注入目录（`~/.agents/skills`、`~/.codex/hooks.json`、`~/.codex/config.toml`、`~/.claude/settings.json`、`~/.gemini/config/hooks.json`）。
   - **保护红线（严禁删除）**：
     - 含 `.git` 的用户代码仓库/worktree（如 `~/orca`）；
     - 认证凭据文件（`auth.json`、`.credentials.json`、敏感 API 配置），除非用户明确要求彻底吊销；
     - 多工具共享根目录（如 `~/.agents/skills`、`~/.gemini`、`~/.codeium`），只能删除目标应用专属子项，绝不整目录删除。

2. **先停进程与后台守护项**：
   - 先停止目标进程并执行 `launchctl bootout`（macOS）或停用计划任务/服务（Windows），防止 SQLite WAL/SHM 损坏与进程自动复活。

3. **先统一归档并校验，再执行删除**：
   - 无论原文件在系统哪个位置，先打包归档至 AI Cleaner 自有备份目录（保留原路径映射）：
     - macOS：`~/Library/Application Support/AI Cleaner/Backups/<id>-<YYYYMMDD-HHMMSS>.zip`
     - Windows：`%LOCALAPPDATA%\AI Cleaner\Backups\<id>-<YYYYMMDD-HHMMSS>.zip`
   - 包内写入记录每项 `originalPath` 与 `sha256` 的 `manifest.json`（`schema: 2`），完成后先校验完整性（`unzip -t` 与 SHA-256）；**校验通过前禁止删除任何原文件**。
   - 若用户需要迁移/留存本地对话，另行导出纯会话压缩包至下载目录（`~/Downloads/<App>-本地会话归档-<YYYYMMDD>.zip`）。

4. **卸载主程序、包管理器与 CLI 软链**：
   - macOS 移除 `.app` 与指向目标应用的 `/usr/local/bin`、`/opt/homebrew/bin`、`~/.local/bin` 软链；如有全局 `npm` 包则 `npm uninstall -g ...`。
   - Windows 按 MSIX / Win32 卸载器 / npm 正常卸载。

5. **外科手术式清理跨 Agent 注入**：
   - 对 `hooks.json`、`settings.json`、`config.toml` 等宿主共享配置，先归档原文，再用结构化 JSON/TOML 解析**只移除目标应用注入条目**，写回后立即校验 JSON/TOML 语法合法。

6. **清理残留与取证核验**：
   - 清理缓存、偏好设置、失效 `Singleton*` 软链（禁止穿透符号链接删除外部目标）与空壳父目录。
   - 复检进程、后台服务、注入文件与磁盘残留均清零，并把归档路径、校验结果、跳过保护项与核验输出汇报给用户。

---

## 4. 安全回滚与恢复（Restore）

当用户要求从既有归档恢复全部文件、某个会话库或单个 `hooks.json` 时：

1. **先盘点并整包校验 SHA-256**：列出 AI Cleaner `Backups` 目录，对目标 ZIP 内所有文件逐条核对 `manifest.json` 的 `sha256` 与字节长度；任意条目校验失败立刻中止、零写入。
2. **优先使用非破坏性安全提取（默认）**：
   - 优先调用 `ai-cleaner-cli restore <zip-path> [--only <filter>]`，或解包到独立的 `Restored/恢复-<app>-<timestamp>/` 目录，绝不覆盖现有文件。
3. **显式确认后才执行原位恢复（`--in-place --confirm`）**：
   - 若用户明确要求按 `originalPath` 写回原位：必须先检查祖先路径无符号链接越权，若目标位置已存在文件，先重命名为 `<file>.pre-restore.<YYYYMMDD-HHMMSS>` 防覆盖备份，再原子写入已校验文件。
