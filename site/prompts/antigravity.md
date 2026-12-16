# Antigravity（`antigravity`）卸载与抽丝剥茧归档档案

> 来源：AI Cleaner GitHub Pages（https://down1982.github.io/ai-cleaner/）  
> 厂商：Google ｜ 风险等级：MEDIUM（含工作区记忆、Brain 产物与 MCP 插件配置）  
> 直链档案：https://down1982.github.io/ai-cleaner/prompts/antigravity.md

## 一、应用摘要

Google Antigravity 智能体开发环境，会话、Brain 产物、自定义规则与插件集中在 ~/.gemini/antigravity、~/.gemini/config 与 Application Support/Antigravity。

## 二、macOS 生态档案

- **主程序路径**：`/Applications/Antigravity.app`
- **Bundle ID**：`com.google.antigravity`
- **npm 包**：无
- **相关进程**：`Antigravity`、`Antigravity Helper`、`language_server_macos`
- **LaunchAgent / LaunchDaemon 模式**：`*google*antigravity*`

### macOS 本地会话与记忆路径
- `~/.gemini/antigravity/brain`
- `~/.gemini/antigravity/conversations`
- `~/.gemini/antigravity/knowledge`
- `~/Library/Application Support/Antigravity/User/workspaceStorage`
- `~/Library/Application Support/Antigravity/User/globalStorage`

### macOS 应用数据与缓存路径
- `~/.gemini/antigravity`
- `~/.gemini/config`
- `~/Library/Application Support/Antigravity`
- `~/Library/Caches/com.google.antigravity*`
- `~/Library/Application Support/Antigravity/Cache`
- `~/Library/Application Support/Antigravity/CachedData`
- `~/Library/Application Support/Antigravity/logs`
- `~/Library/Saved Application State/com.google.antigravity.savedState`

### macOS 跨 Agent 注入与外科手术修补点
- **~/.gemini/config/hooks.json & ~/.gemini/config/plugins**（动作：`backup_then_confirm`）：如与 Gemini CLI 共用 ~/.gemini，切勿无差别清空整个 ~/.gemini 目录

### macOS 防误删保护红线
- `~/.gemini/settings.json（若同时使用 Gemini CLI）`
- `用户工作区项目目录（如 ~/_Workspace/...）`
- `~/.gemini/config/rules（用户手写规则）`

## 三、Windows 生态档案

- **包/安装标识**：`Win32: Antigravity (publisher: Google)`
- **MSIX Family**：无
- **相关进程**：`Antigravity.exe`、`language_server_windows_x64.exe`
- **环境变量覆盖**：无

### Windows 本地会话与数据路径
- `%USERPROFILE%\.gemini\antigravity\brain`
- `%USERPROFILE%\.gemini\antigravity\conversations`
- `%APPDATA%\Antigravity\User\workspaceStorage`
- `%USERPROFILE%\.gemini\antigravity`
- `%USERPROFILE%\.gemini\config`
- `%APPDATA%\Antigravity`
- `%LOCALAPPDATA%\Programs\Antigravity`
- `%APPDATA%\Antigravity\Cache`
- `%APPDATA%\Antigravity\CachedData`
- `%APPDATA%\Antigravity\logs`

### Windows 跨 Agent 注入与修补点
- **%USERPROFILE%\.gemini\config**（动作：`backup_then_confirm`）：可能被其他 Gemini 生态工具共享

### Windows 防误删保护红线
- `%USERPROFILE%\.gemini\settings.json（Gemini CLI 配置）`
- `用户代码仓库目录`

---

## 四、一键复制给本机 AI Agent 的完整卸载提示词

```markdown
请作为本机系统清理与安全取证助手，对我本机的 **Antigravity**（id: `antigravity`）执行“先盘点、先停止、先归档校验、再抽丝剥茧卸载、最后零残留核验”的安全卸载。无需下载外部 GUI，所有操作在本机完成，并严格遵守以下 6 条铁律：

1. **先做只读盘点与保护红线确认（不得提前删除任何文件）**：
   - 自动识别当前操作系统（macOS / Windows）。
   - macOS 重点检查：`/Applications/Antigravity.app`、`~/.gemini/antigravity`、`~/.gemini/config`、`~/Library/Application Support/Antigravity`、`~/.gemini/antigravity/brain`、`~/.gemini/antigravity/conversations`、`~/.gemini/antigravity/knowledge`、`~/Library/Application Support/Antigravity/User/workspaceStorage`、`~/Library/Application Support/Antigravity/User/globalStorage`、`~/Library/Caches/com.google.antigravity*`、`~/Library/Application Support/Antigravity/Cache`、`~/Library/Application Support/Antigravity/CachedData`。
   - Windows 重点检查：`Win32: Antigravity (publisher: Google)`、`%USERPROFILE%\.gemini\antigravity\brain`、`%USERPROFILE%\.gemini\antigravity\conversations`、`%APPDATA%\Antigravity\User\workspaceStorage`、`%USERPROFILE%\.gemini\antigravity`、`%USERPROFILE%\.gemini\config`、`%APPDATA%\Antigravity`、`%LOCALAPPDATA%\Programs\Antigravity`。
   - **保护红线（严禁自动删除）**：~/.gemini/settings.json（若同时使用 Gemini CLI）；用户工作区项目目录（如 ~/_Workspace/...）；~/.gemini/config/rules（用户手写规则）；%USERPROFILE%\.gemini\settings.json（Gemini CLI 配置）；用户代码仓库目录。若命中上述目录，必须跳过删除并在最终报告明确列出。

2. **先停进程与后台驻留项（防止 SQLite WAL/SHM 损坏与自启复活）**：
   - macOS：检查 `pgrep -fl`、`~/Library/LaunchAgents`、`/Library/LaunchAgents`、`/Library/LaunchDaemons`；如有匹配项（`Antigravity`、`Antigravity Helper`、`language_server_macos`、`*google*antigravity*`），先使用 `launchctl bootout` / `kill` 安全停止并备份 plist。
   - Windows：停止进程（`Antigravity.exe`、`language_server_windows_x64.exe`）并检查计划任务/服务（`*Antigravity*`）。

3. **先归档后删除（统一归档到 AI Cleaner 自有目录）**：
   - 无论原文件位于哪个目录，删除或修改任何文件前，先完整归档并保留原路径映射：
     - macOS 归档目录：`~/Library/Application Support/AI Cleaner/Backups/antigravity-<YYYYMMDD-HHMMSS>.zip`
     - Windows 归档目录：`%LOCALAPPDATA%\AI Cleaner\Backups\antigravity-<YYYYMMDD-HHMMSS>.zip`
   - 归档包内包含 `manifest.json`（记录 `schema: 2`、`originalPath`、`archiveRelativePath`、`sha256`、`size`）及原始文件；打包后先运行校验（`unzip -t` 或 SHA-256 核对），**只有校验通过后才能执行后续删除**。
   - 若本机存在本地会话/历史库（如 `~/.gemini/antigravity/brain`、`~/.gemini/antigravity/conversations`、`~/.gemini/antigravity/knowledge`、`~/Library/Application Support/Antigravity/User/workspaceStorage`、`~/Library/Application Support/Antigravity/User/globalStorage`），额外将纯会话副本导出到用户下载目录（`~/Downloads/Antigravity-本地会话归档-<YYYYMMDD>.zip` 或 Windows 下载目录）。

4. **卸载主程序、包管理器安装与 CLI 软链**：
   - macOS：备份并移除 `.app`（如 `/Applications/Antigravity.app`），解除全局 CLI 软链（`/usr/local/bin/agy`、`~/.local/bin/agy`）；检查并清理相关 CLI 安装。
   - Windows：按安装包形态卸载（Win32 卸载程序或程序目录），清理失效快捷方式。

5. **外科手术式清理跨 Agent 注入组件（只移除目标条目，绝不删宿主配置）**：
- **~/.gemini/config/hooks.json & ~/.gemini/config/plugins**（动作：`backup_then_confirm`）：如与 Gemini CLI 共用 ~/.gemini，切勿无差别清空整个 ~/.gemini 目录
   - 修改任何 JSON/TOML 前必须已纳入步骤 3 的归档，并在修改后立即校验 JSON/TOML 语法有效。

6. **清理残留与软链并做零残留取证核验**：
   - 清理失效 `Singleton*` 软链、应用缓存/日志/Preferences（含 `ByHost`），移除清空后的应用父目录（禁止跟随符号链接删除外部目录）。
   - 执行零残留核验：
     - `pgrep -fl -i 'antigravity' || echo 'NO_AGY_PROCESS'`
     - `ls -la ~/Library/Application\ Support/Antigravity ~/.gemini/antigravity 2>/dev/null || echo 'NO_AGY_DATA'`
   - 汇报清单：归档路径与完整性校验结果、会话导出包位置（如有）、已移除文件与注入条目数量、保留的受保护目录，以及零残留复检输出。
```
