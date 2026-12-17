# Codex（`codex`）卸载与抽丝剥茧归档档案

> 来源：AI Cleaner GitHub Pages（https://down1982.github.io/ai-cleaner/）  
> 厂商：OpenAI ｜ 风险等级：MEDIUM（含本地会话与认证凭据）  
> 直链档案：https://down1982.github.io/ai-cleaner/prompts/codex.md

## 一、应用摘要

OpenAI Codex CLI 与桌面端（及 MSIX / npm 分发形态），会话、归档与全局配置集中在 ~/.codex（或 $CODEX_HOME），清理时需注意保护 auth.json 与共享 skills。

## 二、macOS 生态档案

- **主程序路径**：`/Applications/Codex.app`、`~/Applications/Codex.app`
- **Bundle ID**：`com.openai.codex`
- **npm 包**：`@openai/codex`、`@openai/codex-cli`
- **相关进程**：`Codex`、`codex`
- **LaunchAgent / LaunchDaemon 模式**：`*openai*codex*`

### macOS 本地会话与记忆路径
- `~/.codex/sessions`
- `~/.codex/archived_sessions`
- `~/.codex/history.jsonl`
- `~/.codex/log`

### macOS 应用数据与缓存路径
- `~/.codex`
- `~/Library/Application Support/Codex`
- `~/Library/Application Support/com.openai.codex`
- `~/.codex/models_cache.json`
- `~/Library/Caches/com.openai.codex`
- `~/Library/Preferences/com.openai.codex.plist`
- `~/Library/Saved Application State/com.openai.codex.savedState`

### macOS 跨 Agent 注入与外科手术修补点
- **~/.codex/hooks.json & ~/.codex/config.toml**（动作：`backup_then_confirm`）：含 MCP Server、项目信任列表与模型配置；如还需保留 CLI 请勿盲目删除

### macOS 防误删保护红线
- `~/.codex/auth.json（认证凭据，默认只做备份提示或跳过自动清理）`
- `~/.agents/skills（多 Agent 共享目录，切勿整目录删除）`
- `$CODEX_HOME（若设置自定义环境变量需先识别真实路径）`

## 三、Windows 生态档案

- **包/安装标识**：`MSIX: OpenAI.Codex_2p2nqsd0c76g0`、`Win32: Codex (publisher: OpenAI)`、`npm: @openai/codex, @openai/codex-cli`
- **MSIX Family**：`OpenAI.Codex_2p2nqsd0c76g0`
- **相关进程**：`Codex.exe`、`codex.exe`
- **环境变量覆盖**：`CODEX_HOME`

### Windows 本地会话与数据路径
- `%USERPROFILE%\.codex\sessions`
- `%USERPROFILE%\.codex\archived_sessions`
- `%USERPROFILE%\.codex\history.jsonl`
- `%USERPROFILE%\.codex`
- `%APPDATA%\Codex`
- `%LOCALAPPDATA%\Packages\OpenAI.Codex_2p2nqsd0c76g0`
- `%USERPROFILE%\.codex\models_cache.json`
- `%LOCALAPPDATA%\Codex`

### Windows 跨 Agent 注入与修补点
- **%USERPROFILE%\.codex\config.toml & hooks.json**（动作：`backup_before_delete`）：含 MCP 与 Sandbox 配置，务必先归档

### Windows 防误删保护红线
- `%USERPROFILE%\.codex\auth.json（凭据）`
- `%USERPROFILE%\.agents\skills（共享目录）`
- `%CODEX_HOME% 自定义目录`

---

## 四、一键复制给本机 AI Agent 的完整卸载提示词

```markdown
请作为本机系统清理与安全取证助手，对我本机的 **Codex**（id: `codex`）执行“先盘点、先停止、先归档校验、再抽丝剥茧卸载、最后零残留核验”的安全卸载。无需下载外部 GUI，所有操作在本机完成，并严格遵守以下 6 条铁律：

1. **先做只读盘点与保护红线确认（不得提前删除任何文件）**：
   - 自动识别当前操作系统（macOS / Windows）。
   - macOS 重点检查：`/Applications/Codex.app`、`~/Applications/Codex.app`、`~/.codex`、`~/Library/Application Support/Codex`、`~/Library/Application Support/com.openai.codex`、`~/.codex/sessions`、`~/.codex/archived_sessions`、`~/.codex/history.jsonl`、`~/.codex/log`、`~/.codex/models_cache.json`、`~/Library/Caches/com.openai.codex`、`~/Library/Preferences/com.openai.codex.plist`。
   - Windows 重点检查：`MSIX: OpenAI.Codex_2p2nqsd0c76g0`、`Win32: Codex (publisher: OpenAI)`、`npm: @openai/codex, @openai/codex-cli`、`%USERPROFILE%\.codex\sessions`、`%USERPROFILE%\.codex\archived_sessions`、`%USERPROFILE%\.codex\history.jsonl`、`%USERPROFILE%\.codex`、`%APPDATA%\Codex`、`%LOCALAPPDATA%\Packages\OpenAI.Codex_2p2nqsd0c76g0`。
   - **保护红线（严禁自动删除）**：~/.codex/auth.json（认证凭据，默认只做备份提示或跳过自动清理）；~/.agents/skills（多 Agent 共享目录，切勿整目录删除）；$CODEX_HOME（若设置自定义环境变量需先识别真实路径）；%USERPROFILE%\.codex\auth.json（凭据）；%USERPROFILE%\.agents\skills（共享目录）；%CODEX_HOME% 自定义目录。若命中上述目录，必须跳过删除并在最终报告明确列出。

2. **先停进程与后台驻留项（防止 SQLite WAL/SHM 损坏与自启复活）**：
   - macOS：检查 `pgrep -fl`、`~/Library/LaunchAgents`、`/Library/LaunchAgents`、`/Library/LaunchDaemons`；如有匹配项（`Codex`、`codex`、`*openai*codex*`），先使用 `launchctl bootout` / `kill` 安全停止并备份 plist。
   - Windows：停止进程（`Codex.exe`、`codex.exe`）并检查计划任务/服务（`*OpenAI.Codex*`）。

3. **先归档后删除（统一归档到 AI Cleaner 自有目录）**：
   - 无论原文件位于哪个目录，删除或修改任何文件前，先完整归档并保留原路径映射：
     - macOS 归档目录：`~/Library/Application Support/AI Cleaner/Backups/codex-<YYYYMMDD-HHMMSS>.zip`
     - Windows 归档目录：`%LOCALAPPDATA%\AI Cleaner\Backups\codex-<YYYYMMDD-HHMMSS>.zip`
   - 归档包内包含 `manifest.json`（记录 `schema: 2`、`originalPath`、`archiveRelativePath`、`sha256`、`size`）及原始文件；打包后先运行校验（`unzip -t` 或 SHA-256 核对），**只有校验通过后才能执行后续删除**。
   - 若本机存在本地会话/历史库（如 `~/.codex/sessions`、`~/.codex/archived_sessions`、`~/.codex/history.jsonl`、`~/.codex/log`），额外将纯会话副本导出到用户下载目录（`~/Downloads/Codex-本地会话归档-<YYYYMMDD>.zip` 或 Windows 下载目录）。

4. **卸载主程序、包管理器安装与 CLI 软链**：
   - macOS：备份并移除 `.app`（如 `/Applications/Codex.app`），解除全局 CLI 软链（`npm uninstall -g @openai/codex @openai/codex-cli`、`brew uninstall --cask codex（如通过 Homebrew 安装）`）；如通过 npm 全局安装，执行 `npm uninstall -g @openai/codex @openai/codex-cli`。
   - Windows：按安装包形态卸载（MSIX: `OpenAI.Codex_2p2nqsd0c76g0`; npm: `@openai/codex, @openai/codex-cli`; Win32 卸载程序或程序目录），清理失效快捷方式。

5. **外科手术式清理跨 Agent 注入组件（只移除目标条目，绝不删宿主配置）**：
- **~/.codex/hooks.json & ~/.codex/config.toml**（动作：`backup_then_confirm`）：含 MCP Server、项目信任列表与模型配置；如还需保留 CLI 请勿盲目删除
   - 修改任何 JSON/TOML 前必须已纳入步骤 3 的归档，并在修改后立即校验 JSON/TOML 语法有效。

6. **清理残留与软链并做零残留取证核验**：
   - 清理失效 `Singleton*` 软链、应用缓存/日志/Preferences（含 `ByHost`），移除清空后的应用父目录（禁止跟随符号链接删除外部目录）。
   - 执行零残留核验：
     - `pgrep -fl -i 'codex' || echo 'NO_CODEX_PROCESS'`
     - `which codex || echo 'NO_CODEX_CLI'`
     - `npm list -g --depth=0 2>/dev/null | grep -i codex || echo 'NO_CODEX_NPM'`
     - `ls -la ~/.codex ~/Library/Application\ Support/Codex 2>/dev/null || echo 'NO_CODEX_DATA'`
   - 汇报清单：归档路径与完整性校验结果、会话导出包位置（如有）、已移除文件与注入条目数量、保留的受保护目录，以及零残留复检输出。
```
