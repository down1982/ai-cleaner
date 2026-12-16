# Gemini CLI（`gemini-cli`）卸载与抽丝剥茧归档档案

> 来源：AI Cleaner GitHub Pages（https://down1982.github.io/ai-cleaner/）  
> 厂商：Google ｜ 风险等级：MEDIUM（共享 ~/.gemini 目录 · 注意隔离 Antigravity）  
> 直链档案：https://down1982.github.io/ai-cleaner/prompts/gemini-cli.md

## 一、应用摘要

Google 官方 @google/gemini-cli 命令行代理，配置和记忆存储在 ~/.gemini，卸载时严禁误删 Antigravity 共用子目录。

## 二、macOS 生态档案

- **主程序路径**：CLI / 无独立 .app
- **Bundle ID**：无
- **npm 包**：`@google/gemini-cli`
- **相关进程**：`gemini`
- **LaunchAgent / LaunchDaemon 模式**：无

### macOS 本地会话与记忆路径
- `~/.gemini/tmp`
- `~/.gemini/history`
- `~/.gemini/GEMINI.md`

### macOS 应用数据与缓存路径
- `~/.gemini/settings.json`
- `~/.gemini/oauth_creds.json`
- `~/.gemini/tmp`
- `~/.gemini/telemetry.log`

### macOS 跨 Agent 注入与外科手术修补点
- **~/.gemini/settings.json**（动作：`backup_then_confirm`）：含 MCP Server 与身份配置，需先归档

### macOS 防误删保护红线
- `~/.gemini/antigravity（Antigravity 应用专属目录，严禁整删 ~/.gemini）`
- `~/.gemini/config（Antigravity 配置与插件目录）`
- `~/.gemini/oauth_creds.json（凭据，仅备份后按需清理）`

## 三、Windows 生态档案

- **包/安装标识**：`npm: @google/gemini-cli`
- **MSIX Family**：无
- **相关进程**：`gemini.cmd`、`node.exe`
- **环境变量覆盖**：无

### Windows 本地会话与数据路径
- `%USERPROFILE%\.gemini\tmp`
- `%USERPROFILE%\.gemini\GEMINI.md`
- `%USERPROFILE%\.gemini\settings.json`
- `%USERPROFILE%\.gemini\tmp`

### Windows 跨 Agent 注入与修补点
- 本应用暂无已知跨 Agent 注入条目；清理前仍建议只读搜索 `~/.agents/skills`、`~/.codex/hooks.json`、`~/.claude/settings.json`、`~/.gemini/config/hooks.json`。

### Windows 防误删保护红线
- `%USERPROFILE%\.gemini\antigravity 与 config（Antigravity 共用目录，严禁整删 .gemini）`

---

## 四、一键复制给本机 AI Agent 的完整卸载提示词

```markdown
请作为本机系统清理与安全取证助手，对我本机的 **Gemini CLI**（id: `gemini-cli`）执行“先盘点、先停止、先归档校验、再抽丝剥茧卸载、最后零残留核验”的安全卸载。无需下载外部 GUI，所有操作在本机完成，并严格遵守以下 6 条铁律：

1. **先做只读盘点与保护红线确认（不得提前删除任何文件）**：
   - 自动识别当前操作系统（macOS / Windows）。
   - macOS 重点检查：`~/.gemini/settings.json`、`~/.gemini/oauth_creds.json`、`~/.gemini/tmp`、`~/.gemini/tmp`、`~/.gemini/history`、`~/.gemini/GEMINI.md`、`~/.gemini/telemetry.log`。
   - Windows 重点检查：`npm: @google/gemini-cli`、`%USERPROFILE%\.gemini\tmp`、`%USERPROFILE%\.gemini\GEMINI.md`、`%USERPROFILE%\.gemini\settings.json`、`%USERPROFILE%\.gemini\tmp`。
   - **保护红线（严禁自动删除）**：~/.gemini/antigravity（Antigravity 应用专属目录，严禁整删 ~/.gemini）；~/.gemini/config（Antigravity 配置与插件目录）；~/.gemini/oauth_creds.json（凭据，仅备份后按需清理）；%USERPROFILE%\.gemini\antigravity 与 config（Antigravity 共用目录，严禁整删 .gemini）。若命中上述目录，必须跳过删除并在最终报告明确列出。

2. **先停进程与后台驻留项（防止 SQLite WAL/SHM 损坏与自启复活）**：
   - macOS：检查 `pgrep -fl`、`~/Library/LaunchAgents`、`/Library/LaunchAgents`、`/Library/LaunchDaemons`；如有匹配项（`gemini`），先使用 `launchctl bootout` / `kill` 安全停止并备份 plist。
   - Windows：停止进程（`gemini.cmd`、`node.exe`）并检查计划任务/服务（按名称匹配）。

3. **先归档后删除（统一归档到 AI Cleaner 自有目录）**：
   - 无论原文件位于哪个目录，删除或修改任何文件前，先完整归档并保留原路径映射：
     - macOS 归档目录：`~/Library/Application Support/AI Cleaner/Backups/gemini-cli-<YYYYMMDD-HHMMSS>.zip`
     - Windows 归档目录：`%LOCALAPPDATA%\AI Cleaner\Backups\gemini-cli-<YYYYMMDD-HHMMSS>.zip`
   - 归档包内包含 `manifest.json`（记录 `schema: 2`、`originalPath`、`archiveRelativePath`、`sha256`、`size`）及原始文件；打包后先运行校验（`unzip -t` 或 SHA-256 核对），**只有校验通过后才能执行后续删除**。
   - 若本机存在本地会话/历史库（如 `~/.gemini/tmp`、`~/.gemini/history`、`~/.gemini/GEMINI.md`），额外将纯会话副本导出到用户下载目录（`~/Downloads/Gemini CLI-本地会话归档-<YYYYMMDD>.zip` 或 Windows 下载目录）。

4. **卸载主程序、包管理器安装与 CLI 软链**：
   - macOS：备份并移除 `.app`（如 `/Applications/Gemini CLI.app`），解除全局 CLI 软链（`npm uninstall -g @google/gemini-cli`、`brew uninstall gemini-cli（如通过 Homebrew 安装）`）；如通过 npm 全局安装，执行 `npm uninstall -g @google/gemini-cli`。
   - Windows：按安装包形态卸载（npm: `@google/gemini-cli`; Win32 卸载程序或程序目录），清理失效快捷方式。

5. **外科手术式清理跨 Agent 注入组件（只移除目标条目，绝不删宿主配置）**：
- **~/.gemini/settings.json**（动作：`backup_then_confirm`）：含 MCP Server 与身份配置，需先归档
   - 修改任何 JSON/TOML 前必须已纳入步骤 3 的归档，并在修改后立即校验 JSON/TOML 语法有效。

6. **清理残留与软链并做零残留取证核验**：
   - 清理失效 `Singleton*` 软链、应用缓存/日志/Preferences（含 `ByHost`），移除清空后的应用父目录（禁止跟随符号链接删除外部目录）。
   - 执行零残留核验：
     - `which gemini || echo 'NO_GEMINI_CLI'`
     - `npm list -g --depth=0 2>/dev/null | grep -i gemini-cli || echo 'NO_GEMINI_NPM'`
   - 汇报清单：归档路径与完整性校验结果、会话导出包位置（如有）、已移除文件与注入条目数量、保留的受保护目录，以及零残留复检输出。
```
