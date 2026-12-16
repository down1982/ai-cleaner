# Windsurf（`windsurf`）卸载与抽丝剥茧归档档案

> 来源：AI Cleaner GitHub Pages（https://down1982.github.io/ai-cleaner/）  
> 厂商：Codeium ｜ 风险等级：MEDIUM（含 Cascade 会话与 Codeium 索引）  
> 直链档案：https://down1982.github.io/ai-cleaner/prompts/windsurf.md

## 一、应用摘要

Codeium Windsurf IDE，包含 Cascade 对话状态、本地代码向量索引 ~/.codeium/windsurf 与 Electron 配置目录。

## 二、macOS 生态档案

- **主程序路径**：`/Applications/Windsurf.app`
- **Bundle ID**：`com.exafunction.windsurf`
- **npm 包**：无
- **相关进程**：`Windsurf`、`Windsurf Helper`、`language_server_macos`
- **LaunchAgent / LaunchDaemon 模式**：`*exafunction*windsurf*`、`*codeium*`

### macOS 本地会话与记忆路径
- `~/.codeium/windsurf/cascade`
- `~/.codeium/windsurf/memories`
- `~/Library/Application Support/Windsurf/User/workspaceStorage`
- `~/Library/Application Support/Windsurf/User/globalStorage`

### macOS 应用数据与缓存路径
- `~/Library/Application Support/Windsurf`
- `~/.codeium/windsurf`
- `~/.windsurf`
- `~/Library/Caches/com.exafunction.windsurf*`
- `~/Library/Preferences/com.exafunction.windsurf.plist`
- `~/Library/Saved Application State/com.exafunction.windsurf.savedState`
- `~/Library/Logs/Windsurf`

### macOS 跨 Agent 注入与外科手术修补点
- **~/.codeium**（动作：`backup_then_confirm`）：若同时在其他 IDE 中使用 Codeium 插件，仅清理 ~/.codeium/windsurf 子目录

### macOS 防误删保护红线
- `其他 IDE 的 ~/.codeium 插件配置（非 windsurf 子目录）`

## 三、Windows 生态档案

- **包/安装标识**：`Win32: Windsurf (publisher: Codeium)`、`%LOCALAPPDATA%\Programs\Windsurf`
- **MSIX Family**：无
- **相关进程**：`Windsurf.exe`
- **环境变量覆盖**：无

### Windows 本地会话与数据路径
- `%USERPROFILE%\.codeium\windsurf\cascade`
- `%USERPROFILE%\.codeium\windsurf\memories`
- `%APPDATA%\Windsurf\User\workspaceStorage`
- `%APPDATA%\Windsurf`
- `%USERPROFILE%\.codeium\windsurf`
- `%USERPROFILE%\.windsurf`
- `%APPDATA%\Windsurf\Cache`
- `%APPDATA%\Windsurf\CachedData`
- `%APPDATA%\Windsurf\logs`

### Windows 跨 Agent 注入与修补点
- **%USERPROFILE%\.codeium\windsurf\mcp_config.json**（动作：`backup_before_delete`）：Windsurf MCP 配置

### Windows 防误删保护红线
- `%USERPROFILE%\.codeium 下其他 IDE 插件目录`

---

## 四、一键复制给本机 AI Agent 的完整卸载提示词

```markdown
请作为本机系统清理与安全取证助手，对我本机的 **Windsurf**（id: `windsurf`）执行“先盘点、先停止、先归档校验、再抽丝剥茧卸载、最后零残留核验”的安全卸载。无需下载外部 GUI，所有操作在本机完成，并严格遵守以下 6 条铁律：

1. **先做只读盘点与保护红线确认（不得提前删除任何文件）**：
   - 自动识别当前操作系统（macOS / Windows）。
   - macOS 重点检查：`/Applications/Windsurf.app`、`~/Library/Application Support/Windsurf`、`~/.codeium/windsurf`、`~/.windsurf`、`~/.codeium/windsurf/cascade`、`~/.codeium/windsurf/memories`、`~/Library/Application Support/Windsurf/User/workspaceStorage`、`~/Library/Application Support/Windsurf/User/globalStorage`、`~/Library/Caches/com.exafunction.windsurf*`、`~/Library/Preferences/com.exafunction.windsurf.plist`、`~/Library/Saved Application State/com.exafunction.windsurf.savedState`、`~/Library/Logs/Windsurf`。
   - Windows 重点检查：`Win32: Windsurf (publisher: Codeium)`、`%LOCALAPPDATA%\Programs\Windsurf`、`%USERPROFILE%\.codeium\windsurf\cascade`、`%USERPROFILE%\.codeium\windsurf\memories`、`%APPDATA%\Windsurf\User\workspaceStorage`、`%APPDATA%\Windsurf`、`%USERPROFILE%\.codeium\windsurf`、`%USERPROFILE%\.windsurf`。
   - **保护红线（严禁自动删除）**：其他 IDE 的 ~/.codeium 插件配置（非 windsurf 子目录）；%USERPROFILE%\.codeium 下其他 IDE 插件目录。若命中上述目录，必须跳过删除并在最终报告明确列出。

2. **先停进程与后台驻留项（防止 SQLite WAL/SHM 损坏与自启复活）**：
   - macOS：检查 `pgrep -fl`、`~/Library/LaunchAgents`、`/Library/LaunchAgents`、`/Library/LaunchDaemons`；如有匹配项（`Windsurf`、`Windsurf Helper`、`language_server_macos`、`*exafunction*windsurf*`、`*codeium*`），先使用 `launchctl bootout` / `kill` 安全停止并备份 plist。
   - Windows：停止进程（`Windsurf.exe`）并检查计划任务/服务（`*Windsurf*`）。

3. **先归档后删除（统一归档到 AI Cleaner 自有目录）**：
   - 无论原文件位于哪个目录，删除或修改任何文件前，先完整归档并保留原路径映射：
     - macOS 归档目录：`~/Library/Application Support/AI Cleaner/Backups/windsurf-<YYYYMMDD-HHMMSS>.zip`
     - Windows 归档目录：`%LOCALAPPDATA%\AI Cleaner\Backups\windsurf-<YYYYMMDD-HHMMSS>.zip`
   - 归档包内包含 `manifest.json`（记录 `schema: 2`、`originalPath`、`archiveRelativePath`、`sha256`、`size`）及原始文件；打包后先运行校验（`unzip -t` 或 SHA-256 核对），**只有校验通过后才能执行后续删除**。
   - 若本机存在本地会话/历史库（如 `~/.codeium/windsurf/cascade`、`~/.codeium/windsurf/memories`、`~/Library/Application Support/Windsurf/User/workspaceStorage`、`~/Library/Application Support/Windsurf/User/globalStorage`），额外将纯会话副本导出到用户下载目录（`~/Downloads/Windsurf-本地会话归档-<YYYYMMDD>.zip` 或 Windows 下载目录）。

4. **卸载主程序、包管理器安装与 CLI 软链**：
   - macOS：备份并移除 `.app`（如 `/Applications/Windsurf.app`），解除全局 CLI 软链（`/usr/local/bin/windsurf`）；检查并清理相关 CLI 安装。
   - Windows：按安装包形态卸载（Win32 卸载程序或程序目录），清理失效快捷方式。

5. **外科手术式清理跨 Agent 注入组件（只移除目标条目，绝不删宿主配置）**：
- **~/.codeium**（动作：`backup_then_confirm`）：若同时在其他 IDE 中使用 Codeium 插件，仅清理 ~/.codeium/windsurf 子目录
   - 修改任何 JSON/TOML 前必须已纳入步骤 3 的归档，并在修改后立即校验 JSON/TOML 语法有效。

6. **清理残留与软链并做零残留取证核验**：
   - 清理失效 `Singleton*` 软链、应用缓存/日志/Preferences（含 `ByHost`），移除清空后的应用父目录（禁止跟随符号链接删除外部目录）。
   - 执行零残留核验：
     - `pgrep -fl -i 'windsurf' || echo 'NO_WINDSURF_PROCESS'`
     - `ls -la ~/Library/Application\ Support/Windsurf ~/.codeium/windsurf 2>/dev/null || echo 'NO_WINDSURF_DATA'`
   - 汇报清单：归档路径与完整性校验结果、会话导出包位置（如有）、已移除文件与注入条目数量、保留的受保护目录，以及零残留复检输出。
```
