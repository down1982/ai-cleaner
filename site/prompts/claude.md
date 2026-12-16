# Claude / Claude Code（`claude`）卸载与抽丝剥茧归档档案

> 来源：AI Cleaner GitHub Pages（https://down1982.github.io/ai-cleaner/）  
> 厂商：Anthropic ｜ 风险等级：MEDIUM（桌面端与 CLI 共存 · 含项目会话）  
> 直链档案：https://down1982.github.io/ai-cleaner/prompts/claude.md

## 一、应用摘要

Anthropic Claude 桌面客户端与 Claude Code CLI，涉及桌面版 Electron 数据目录与 ~/.claude（或 $CLAUDE_CONFIG_DIR）中的项目会话、MCP 配置及 hooks。

## 二、macOS 生态档案

- **主程序路径**：`/Applications/Claude.app`、`~/Applications/Claude.app`
- **Bundle ID**：`com.anthropic.claudefordesktop`
- **npm 包**：`@anthropic-ai/claude-code`
- **相关进程**：`Claude`、`Claude Helper`、`claude`
- **LaunchAgent / LaunchDaemon 模式**：`*anthropic*claude*`

### macOS 本地会话与记忆路径
- `~/.claude/projects`
- `~/.claude/history.jsonl`
- `~/.claude/todos`
- `~/.claude/plans`

### macOS 应用数据与缓存路径
- `~/.claude`
- `~/Library/Application Support/Claude`
- `~/Library/Application Support/com.anthropic.claudefordesktop`
- `~/.claude/shell-snapshots`
- `~/Library/Caches/com.anthropic.claudefordesktop`
- `~/Library/Caches/com.anthropic.claudefordesktop.ShipIt`
- `~/Library/HTTPStorages/com.anthropic.claudefordesktop`
- `~/Library/Preferences/com.anthropic.claudefordesktop.plist`
- `~/Library/Saved Application State/com.anthropic.claudefordesktop.savedState`
- `~/Library/Logs/Claude`

### macOS 跨 Agent 注入与外科手术修补点
- **~/.claude.json**（动作：`backup_then_confirm`）：保存全局 MCP 服务器、项目审批记录与 CLI 状态，按需归档后再移除
- **~/.claude/settings.json**（动作：`backup_then_confirm`）：含权限规则、环境变量与 hooks

### macOS 防误删保护红线
- `~/.claude/.credentials.json 与钥匙串登录凭据`
- `$CLAUDE_CONFIG_DIR 自定义配置目录`
- `~/.agents/skills 共享技能目录`

## 三、Windows 生态档案

- **包/安装标识**：`Win32: Claude (publisher: Anthropic / Anthropic, PBC)`、`npm: @anthropic-ai/claude-code`
- **MSIX Family**：无
- **相关进程**：`Claude.exe`、`claude.exe`
- **环境变量覆盖**：`CLAUDE_CONFIG_DIR`

### Windows 本地会话与数据路径
- `%USERPROFILE%\.claude\projects`
- `%USERPROFILE%\.claude\history.jsonl`
- `%USERPROFILE%\.claude\todos`
- `%USERPROFILE%\.claude`
- `%USERPROFILE%\.claude.json`
- `%APPDATA%\Claude`
- `%LOCALAPPDATA%\AnthropicClaude`
- `%USERPROFILE%\.claude\shell-snapshots`
- `%APPDATA%\Claude\Cache`
- `%APPDATA%\Claude\logs`

### Windows 跨 Agent 注入与修补点
- **%USERPROFILE%\.claude.json & settings.json**（动作：`backup_before_delete`）：含 MCP 服务器清单与权限审批记录

### Windows 防误删保护红线
- `%USERPROFILE%\.claude\.credentials.json`
- `%CLAUDE_CONFIG_DIR% 自定义目录`

---

## 四、一键复制给本机 AI Agent 的完整卸载提示词

```markdown
请作为本机系统清理与安全取证助手，对我本机的 **Claude / Claude Code**（id: `claude`）执行“先盘点、先停止、先归档校验、再抽丝剥茧卸载、最后零残留核验”的安全卸载。无需下载外部 GUI，所有操作在本机完成，并严格遵守以下 6 条铁律：

1. **先做只读盘点与保护红线确认（不得提前删除任何文件）**：
   - 自动识别当前操作系统（macOS / Windows）。
   - macOS 重点检查：`/Applications/Claude.app`、`~/Applications/Claude.app`、`~/.claude`、`~/Library/Application Support/Claude`、`~/Library/Application Support/com.anthropic.claudefordesktop`、`~/.claude/projects`、`~/.claude/history.jsonl`、`~/.claude/todos`、`~/.claude/plans`、`~/.claude/shell-snapshots`、`~/Library/Caches/com.anthropic.claudefordesktop`、`~/Library/Caches/com.anthropic.claudefordesktop.ShipIt`。
   - Windows 重点检查：`Win32: Claude (publisher: Anthropic / Anthropic, PBC)`、`npm: @anthropic-ai/claude-code`、`%USERPROFILE%\.claude\projects`、`%USERPROFILE%\.claude\history.jsonl`、`%USERPROFILE%\.claude\todos`、`%USERPROFILE%\.claude`、`%USERPROFILE%\.claude.json`、`%APPDATA%\Claude`、`%LOCALAPPDATA%\AnthropicClaude`。
   - **保护红线（严禁自动删除）**：~/.claude/.credentials.json 与钥匙串登录凭据；$CLAUDE_CONFIG_DIR 自定义配置目录；~/.agents/skills 共享技能目录；%USERPROFILE%\.claude\.credentials.json；%CLAUDE_CONFIG_DIR% 自定义目录。若命中上述目录，必须跳过删除并在最终报告明确列出。

2. **先停进程与后台驻留项（防止 SQLite WAL/SHM 损坏与自启复活）**：
   - macOS：检查 `pgrep -fl`、`~/Library/LaunchAgents`、`/Library/LaunchAgents`、`/Library/LaunchDaemons`；如有匹配项（`Claude`、`Claude Helper`、`claude`、`*anthropic*claude*`），先使用 `launchctl bootout` / `kill` 安全停止并备份 plist。
   - Windows：停止进程（`Claude.exe`、`claude.exe`）并检查计划任务/服务（`*Anthropic*Claude*`）。

3. **先归档后删除（统一归档到 AI Cleaner 自有目录）**：
   - 无论原文件位于哪个目录，删除或修改任何文件前，先完整归档并保留原路径映射：
     - macOS 归档目录：`~/Library/Application Support/AI Cleaner/Backups/claude-<YYYYMMDD-HHMMSS>.zip`
     - Windows 归档目录：`%LOCALAPPDATA%\AI Cleaner\Backups\claude-<YYYYMMDD-HHMMSS>.zip`
   - 归档包内包含 `manifest.json`（记录 `schema: 2`、`originalPath`、`archiveRelativePath`、`sha256`、`size`）及原始文件；打包后先运行校验（`unzip -t` 或 SHA-256 核对），**只有校验通过后才能执行后续删除**。
   - 若本机存在本地会话/历史库（如 `~/.claude/projects`、`~/.claude/history.jsonl`、`~/.claude/todos`、`~/.claude/plans`），额外将纯会话副本导出到用户下载目录（`~/Downloads/Claude / Claude Code-本地会话归档-<YYYYMMDD>.zip` 或 Windows 下载目录）。

4. **卸载主程序、包管理器安装与 CLI 软链**：
   - macOS：备份并移除 `.app`（如 `/Applications/Claude / Claude Code.app`），解除全局 CLI 软链（`npm uninstall -g @anthropic-ai/claude-code`、`~/.local/bin/claude 或 /usr/local/bin/claude（若为独立安装脚本写入）`）；如通过 npm 全局安装，执行 `npm uninstall -g @anthropic-ai/claude-code`。
   - Windows：按安装包形态卸载（npm: `@anthropic-ai/claude-code`; Win32 卸载程序或程序目录），清理失效快捷方式。

5. **外科手术式清理跨 Agent 注入组件（只移除目标条目，绝不删宿主配置）**：
- **~/.claude.json**（动作：`backup_then_confirm`）：保存全局 MCP 服务器、项目审批记录与 CLI 状态，按需归档后再移除
- **~/.claude/settings.json**（动作：`backup_then_confirm`）：含权限规则、环境变量与 hooks
   - 修改任何 JSON/TOML 前必须已纳入步骤 3 的归档，并在修改后立即校验 JSON/TOML 语法有效。

6. **清理残留与软链并做零残留取证核验**：
   - 清理失效 `Singleton*` 软链、应用缓存/日志/Preferences（含 `ByHost`），移除清空后的应用父目录（禁止跟随符号链接删除外部目录）。
   - 执行零残留核验：
     - `pgrep -fl -i 'claude|anthropic' || echo 'NO_CLAUDE_PROCESS'`
     - `which claude || echo 'NO_CLAUDE_CLI'`
     - `ls -la ~/Library/Application\ Support/Claude ~/.claude ~/.claude.json 2>/dev/null || echo 'NO_CLAUDE_DATA'`
   - 汇报清单：归档路径与完整性校验结果、会话导出包位置（如有）、已移除文件与注入条目数量、保留的受保护目录，以及零残留复检输出。
```
