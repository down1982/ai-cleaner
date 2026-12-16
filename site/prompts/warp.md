# Warp（`warp`）卸载与抽丝剥茧归档档案

> 来源：AI Cleaner GitHub Pages（https://down1982.github.io/ai-cleaner/）  
> 厂商：Denver Technologies / Warp ｜ 风险等级：MEDIUM（现代 AI 终端 · 含本地命令库与 AI 历史）  
> 直链档案：https://down1982.github.io/ai-cleaner/prompts/warp.md

## 一、应用摘要

Warp 智能终端，本地 SQLite 命令历史、工作流、主题和 AI 对话状态保存在 ~/.warp 与 Application Support。

## 二、macOS 生态档案

- **主程序路径**：`/Applications/Warp.app`
- **Bundle ID**：`dev.warp.Warp-Stable`
- **npm 包**：无
- **相关进程**：`Warp`、`stable`
- **LaunchAgent / LaunchDaemon 模式**：`*warp*`

### macOS 本地会话与记忆路径
- `~/Library/Application Support/dev.warp.Warp-Stable/warp.sqlite*`
- `~/.warp`

### macOS 应用数据与缓存路径
- `~/Library/Application Support/dev.warp.Warp-Stable`
- `~/Library/Group Containers/2BBY89MBSN.dev.warp`
- `~/.warp`
- `~/Library/Caches/dev.warp.Warp-Stable`
- `~/Library/Preferences/dev.warp.Warp-Stable.plist`
- `~/Library/Saved Application State/dev.warp.Warp-Stable.savedState`
- `~/Library/Logs/warp.log*`

### macOS 跨 Agent 注入与外科手术修补点
- **~/.zshrc / ~/.bash_profile / ~/.config/fish**（动作：`read_only_check`）：仅检查是否有 Warp 手动注入的 shell hook 片段，提示用户确认

### macOS 防误删保护红线
- `用户的 ~/.zshrc 与 ~/.warp/themes（迁移前务必归档）`

## 三、Windows 生态档案

- **包/安装标识**：`Win32: Warp (publisher: Denver Technologies, Inc.)`
- **MSIX Family**：无
- **相关进程**：`Warp.exe`
- **环境变量覆盖**：无

### Windows 本地会话与数据路径
- `%LOCALAPPDATA%\warp\Warp\data\warp.sqlite*`
- `%LOCALAPPDATA%\warp`
- `%APPDATA%\warp`
- `%LOCALAPPDATA%\warp\Warp\logs`

### Windows 跨 Agent 注入与修补点
- 本应用暂无已知跨 Agent 注入条目；清理前仍建议只读搜索 `~/.agents/skills`、`~/.codex/hooks.json`、`~/.claude/settings.json`、`~/.gemini/config/hooks.json`。

### Windows 防误删保护红线
- `PowerShell Profile 中的自定义配置`

---

## 四、一键复制给本机 AI Agent 的完整卸载提示词

```markdown
请作为本机系统清理与安全取证助手，对我本机的 **Warp**（id: `warp`）执行“先盘点、先停止、先归档校验、再抽丝剥茧卸载、最后零残留核验”的安全卸载。无需下载外部 GUI，所有操作在本机完成，并严格遵守以下 6 条铁律：

1. **先做只读盘点与保护红线确认（不得提前删除任何文件）**：
   - 自动识别当前操作系统（macOS / Windows）。
   - macOS 重点检查：`/Applications/Warp.app`、`~/Library/Application Support/dev.warp.Warp-Stable`、`~/Library/Group Containers/2BBY89MBSN.dev.warp`、`~/.warp`、`~/Library/Application Support/dev.warp.Warp-Stable/warp.sqlite*`、`~/.warp`、`~/Library/Caches/dev.warp.Warp-Stable`、`~/Library/Preferences/dev.warp.Warp-Stable.plist`、`~/Library/Saved Application State/dev.warp.Warp-Stable.savedState`、`~/Library/Logs/warp.log*`。
   - Windows 重点检查：`Win32: Warp (publisher: Denver Technologies, Inc.)`、`%LOCALAPPDATA%\warp\Warp\data\warp.sqlite*`、`%LOCALAPPDATA%\warp`、`%APPDATA%\warp`。
   - **保护红线（严禁自动删除）**：用户的 ~/.zshrc 与 ~/.warp/themes（迁移前务必归档）；PowerShell Profile 中的自定义配置。若命中上述目录，必须跳过删除并在最终报告明确列出。

2. **先停进程与后台驻留项（防止 SQLite WAL/SHM 损坏与自启复活）**：
   - macOS：检查 `pgrep -fl`、`~/Library/LaunchAgents`、`/Library/LaunchAgents`、`/Library/LaunchDaemons`；如有匹配项（`Warp`、`stable`、`*warp*`），先使用 `launchctl bootout` / `kill` 安全停止并备份 plist。
   - Windows：停止进程（`Warp.exe`）并检查计划任务/服务（按名称匹配）。

3. **先归档后删除（统一归档到 AI Cleaner 自有目录）**：
   - 无论原文件位于哪个目录，删除或修改任何文件前，先完整归档并保留原路径映射：
     - macOS 归档目录：`~/Library/Application Support/AI Cleaner/Backups/warp-<YYYYMMDD-HHMMSS>.zip`
     - Windows 归档目录：`%LOCALAPPDATA%\AI Cleaner\Backups\warp-<YYYYMMDD-HHMMSS>.zip`
   - 归档包内包含 `manifest.json`（记录 `schema: 2`、`originalPath`、`archiveRelativePath`、`sha256`、`size`）及原始文件；打包后先运行校验（`unzip -t` 或 SHA-256 核对），**只有校验通过后才能执行后续删除**。
   - 若本机存在本地会话/历史库（如 `~/Library/Application Support/dev.warp.Warp-Stable/warp.sqlite*`、`~/.warp`），额外将纯会话副本导出到用户下载目录（`~/Downloads/Warp-本地会话归档-<YYYYMMDD>.zip` 或 Windows 下载目录）。

4. **卸载主程序、包管理器安装与 CLI 软链**：
   - macOS：备份并移除 `.app`（如 `/Applications/Warp.app`），解除全局 CLI 软链（检查 /usr/local/bin、/opt/homebrew/bin、~/.local/bin 指向目标 .app 的软链）；检查并清理相关 CLI 安装。
   - Windows：按安装包形态卸载（Win32 卸载程序或程序目录），清理失效快捷方式。

5. **外科手术式清理跨 Agent 注入组件（只移除目标条目，绝不删宿主配置）**：
- **~/.zshrc / ~/.bash_profile / ~/.config/fish**（动作：`read_only_check`）：仅检查是否有 Warp 手动注入的 shell hook 片段，提示用户确认
   - 修改任何 JSON/TOML 前必须已纳入步骤 3 的归档，并在修改后立即校验 JSON/TOML 语法有效。

6. **清理残留与软链并做零残留取证核验**：
   - 清理失效 `Singleton*` 软链、应用缓存/日志/Preferences（含 `ByHost`），移除清空后的应用父目录（禁止跟随符号链接删除外部目录）。
   - 执行零残留核验：
     - `pgrep -fl -i 'dev.warp|Warp.app' || echo 'NO_WARP_PROCESS'`
     - `ls -la ~/Library/Application\ Support/dev.warp.Warp-Stable ~/.warp 2>/dev/null || echo 'NO_WARP_DATA'`
   - 汇报清单：归档路径与完整性校验结果、会话导出包位置（如有）、已移除文件与注入条目数量、保留的受保护目录，以及零残留复检输出。
```
