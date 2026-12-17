# Orca（`orca`）卸载与抽丝剥茧归档档案

> 来源：AI Cleaner GitHub Pages（https://down1982.github.io/ai-cleaner/）  
> 厂商：Stably AI ｜ 风险等级：HIGH（高侵入 · 跨 Agent 注入）  
> 直链档案：https://down1982.github.io/ai-cleaner/prompts/orca.md

## 一、应用摘要

跨 Agent 桌面编排与 Computer Use 工具，会在本机写入多套 SQLite 会话/Vault 库，并向 Codex、Claude、Antigravity 注入全局 Skills 与 Hooks。

## 二、macOS 生态档案

- **主程序路径**：`/Applications/Orca.app`、`~/Applications/Orca.app`
- **Bundle ID**：`com.stablyai.orca`
- **npm 包**：无
- **相关进程**：`Orca`、`Orca Helper`、`Orca Helper (Renderer)`、`Orca Helper (GPU)`、`orca-daemon`
- **LaunchAgent / LaunchDaemon 模式**：`*stablyai*orca*`、`*orca*`

### macOS 本地会话与记忆路径
- `~/Library/Application Support/orca/agent-session-domain.db*`
- `~/Library/Application Support/orca/agent-session-attachments`
- `~/Library/Application Support/orca/agent-session-runtimes`
- `~/Library/Application Support/orca/ai-vault`
- `~/Library/Application Support/orca/orchestration.db*`
- `~/Library/Application Support/orca/bot-items.sqlite*`
- `~/Library/Application Support/orca/bot-work.sqlite*`
- `~/Library/Application Support/orca/bot-look-around.json`
- `~/Library/Application Support/orca/profiles`
- `~/Library/Application Support/orca/terminal-history`
- `~/Library/Application Support/orca/claude-agent-view`
- `~/Library/Application Support/orca/codex-accounts`
- `~/Library/Application Support/orca/agent-model-catalog.db*`
- `~/Library/Application Support/orca/mobile-notification-dismissals.db*`
- `~/Library/Application Support/orca/orca-*.json`
- `~/.orca/bots`

### macOS 应用数据与缓存路径
- `~/Library/Application Support/orca`
- `~/.orca`
- `~/Library/Caches/orca-updater`
- `~/Library/Caches/com.stablyai.orca`
- `~/Library/Caches/com.stablyai.orca.ShipIt`
- `~/Library/HTTPStorages/com.stablyai.orca`
- `~/Library/Preferences/com.stablyai.orca.plist`
- `~/Library/Preferences/ByHost/com.stablyai.orca.*`
- `~/Library/Saved Application State/com.stablyai.orca.savedState`
- `~/Library/Logs/orca`

### macOS 跨 Agent 注入与外科手术修补点
- **~/.orca/agent-hooks**（动作：`delete_dir`）：Orca 私自落盘的 Hook 脚本目录
- **~/.agents/skills/{orca-cli,orca-computer-use,orchestration}**（动作：`delete_if_mentions_orca`）：仅当 SKILL.md 明确属于 Orca 时删除，同时检查 ~/.codex/skills 与 ~/.claude/skills 同名目录
- **~/.codex/hooks.json**（动作：`surgical_json_patch`）：仅剔除命令/路径包含 .orca 或 orca 的 hook 条目，保留文件与其他 hook
- **~/.gemini/config/hooks.json**（动作：`surgical_json_patch`）：仅剔除指向 .orca/agent-hooks 的 Antigravity hook 条目
- **~/.claude/settings.json & ~/.claude/hooks.json**（动作：`surgical_json_patch`）：仅剔除包含 .orca 或 orca 的 hook/plugin 条目，禁止整文件删除
- **~/.codex/config.toml**（动作：`surgical_toml_patch`）：仅移除 [projects."~/.orca/bots"] 及其相关 trust 表项，完整保留其余 Codex 配置

### macOS 防误删保护红线
- `~/orca（可能包含用户的 Git 仓库与 worktree，严禁自动删除）`
- `第三方代理/自定义脚本（例如 ~/Library/Application Support/Gemini77/* 或非 Stably AI 组件）`
- `~/.codex、~/.claude、~/.gemini/config 的主体配置与凭据文件`

## 三、Windows 生态档案

- **包/安装标识**：`Win32: Orca (publisher: stablyai)`、`%LOCALAPPDATA%\Programs\Orca`、`%LOCALAPPDATA%\orca-updater`
- **MSIX Family**：无
- **相关进程**：`Orca.exe`、`orca-daemon.exe`
- **环境变量覆盖**：无

### Windows 本地会话与数据路径
- `%APPDATA%\orca\agent-session-domain.db*`
- `%APPDATA%\orca\agent-session-attachments`
- `%APPDATA%\orca\orchestration.db*`
- `%APPDATA%\orca\bot-items.sqlite*`
- `%USERPROFILE%\.orca\bots`
- `%APPDATA%\orca`
- `%LOCALAPPDATA%\orca`
- `%LOCALAPPDATA%\orca-updater`
- `%USERPROFILE%\.orca`
- `%APPDATA%\orca\Cache`
- `%APPDATA%\orca\GPUCache`
- `%APPDATA%\orca\Code Cache`
- `%APPDATA%\orca\logs`

### Windows 跨 Agent 注入与修补点
- **%USERPROFILE%\.orca\agent-hooks**（动作：`delete_dir`）：Orca 注入脚本目录
- **%USERPROFILE%\.agents\skills\{orca-cli,orca-computer-use,orchestration}**（动作：`delete_if_mentions_orca`）：检查 SKILL.md 归属后移除 Orca skills
- **%USERPROFILE%\.codex\hooks.json & config.toml**（动作：`surgical_patch`）：仅剔除 .orca 相关 hook 与 bots trust 表项
- **%USERPROFILE%\.claude\settings.json & %USERPROFILE%\.gemini\config\hooks.json**（动作：`surgical_json_patch`）：仅移除 Orca 条目，保留原有配置

### Windows 防误删保护红线
- `%USERPROFILE%\orca（检查是否含 .git 仓库或工作区，严禁误删）`
- `%USERPROFILE%\.codex\auth.json 与 %USERPROFILE%\.claude 凭据`

---

## 四、一键复制给本机 AI Agent 的完整卸载提示词

```markdown
请作为本机系统清理与安全取证助手，对我本机的 **Orca**（id: `orca`）执行“先盘点、先停止、先归档校验、再抽丝剥茧卸载、最后零残留核验”的安全卸载。无需下载外部 GUI，所有操作在本机完成，并严格遵守以下 6 条铁律：

1. **先做只读盘点与保护红线确认（不得提前删除任何文件）**：
   - 自动识别当前操作系统（macOS / Windows）。
   - macOS 重点检查：`/Applications/Orca.app`、`~/Applications/Orca.app`、`~/Library/Application Support/orca`、`~/.orca`、`~/Library/Application Support/orca/agent-session-domain.db*`、`~/Library/Application Support/orca/agent-session-attachments`、`~/Library/Application Support/orca/agent-session-runtimes`、`~/Library/Application Support/orca/ai-vault`、`~/Library/Application Support/orca/orchestration.db*`、`~/Library/Application Support/orca/bot-items.sqlite*`、`~/Library/Application Support/orca/bot-work.sqlite*`、`~/Library/Application Support/orca/bot-look-around.json`。
   - Windows 重点检查：`Win32: Orca (publisher: stablyai)`、`%LOCALAPPDATA%\Programs\Orca`、`%LOCALAPPDATA%\orca-updater`、`%APPDATA%\orca\agent-session-domain.db*`、`%APPDATA%\orca\agent-session-attachments`、`%APPDATA%\orca\orchestration.db*`、`%APPDATA%\orca\bot-items.sqlite*`、`%USERPROFILE%\.orca\bots`、`%APPDATA%\orca`、`%LOCALAPPDATA%\orca`。
   - **保护红线（严禁自动删除）**：~/orca（可能包含用户的 Git 仓库与 worktree，严禁自动删除）；第三方代理/自定义脚本（例如 ~/Library/Application Support/Gemini77/* 或非 Stably AI 组件）；~/.codex、~/.claude、~/.gemini/config 的主体配置与凭据文件；%USERPROFILE%\orca（检查是否含 .git 仓库或工作区，严禁误删）；%USERPROFILE%\.codex\auth.json 与 %USERPROFILE%\.claude 凭据。若命中上述目录，必须跳过删除并在最终报告明确列出。

2. **先停进程与后台驻留项（防止 SQLite WAL/SHM 损坏与自启复活）**：
   - macOS：检查 `pgrep -fl`、`~/Library/LaunchAgents`、`/Library/LaunchAgents`、`/Library/LaunchDaemons`；如有匹配项（`Orca`、`Orca Helper`、`Orca Helper (Renderer)`、`Orca Helper (GPU)`、`orca-daemon`、`*stablyai*orca*`、`*orca*`），先使用 `launchctl bootout` / `kill` 安全停止并备份 plist。
   - Windows：停止进程（`Orca.exe`、`orca-daemon.exe`）并检查计划任务/服务（`*Orca*`、`*stablyai*`）。

3. **先归档后删除（统一归档到 AI Cleaner 自有目录）**：
   - 无论原文件位于哪个目录，删除或修改任何文件前，先完整归档并保留原路径映射：
     - macOS 归档目录：`~/Library/Application Support/AI Cleaner/Backups/orca-<YYYYMMDD-HHMMSS>.zip`
     - Windows 归档目录：`%LOCALAPPDATA%\AI Cleaner\Backups\orca-<YYYYMMDD-HHMMSS>.zip`
   - 归档包内包含 `manifest.json`（记录 `schema: 2`、`originalPath`、`archiveRelativePath`、`sha256`、`size`）及原始文件；打包后先运行校验（`unzip -t` 或 SHA-256 核对），**只有校验通过后才能执行后续删除**。
   - 若本机存在本地会话/历史库（如 `~/Library/Application Support/orca/agent-session-domain.db*`、`~/Library/Application Support/orca/agent-session-attachments`、`~/Library/Application Support/orca/agent-session-runtimes`、`~/Library/Application Support/orca/ai-vault`、`~/Library/Application Support/orca/orchestration.db*`），额外将纯会话副本导出到用户下载目录（`~/Downloads/Orca-本地会话归档-<YYYYMMDD>.zip` 或 Windows 下载目录）。

4. **卸载主程序、包管理器安装与 CLI 软链**：
   - macOS：备份并移除 `.app`（如 `/Applications/Orca.app`），解除全局 CLI 软链（`/usr/local/bin/orca`、`/opt/homebrew/bin/orca`、`~/.local/bin/orca`）；检查并清理相关 CLI 安装。
   - Windows：按安装包形态卸载（Win32 卸载程序或程序目录），清理失效快捷方式。

5. **外科手术式清理跨 Agent 注入组件（只移除目标条目，绝不删宿主配置）**：
- **~/.orca/agent-hooks**（动作：`delete_dir`）：Orca 私自落盘的 Hook 脚本目录
- **~/.agents/skills/{orca-cli,orca-computer-use,orchestration}**（动作：`delete_if_mentions_orca`）：仅当 SKILL.md 明确属于 Orca 时删除，同时检查 ~/.codex/skills 与 ~/.claude/skills 同名目录
- **~/.codex/hooks.json**（动作：`surgical_json_patch`）：仅剔除命令/路径包含 .orca 或 orca 的 hook 条目，保留文件与其他 hook
- **~/.gemini/config/hooks.json**（动作：`surgical_json_patch`）：仅剔除指向 .orca/agent-hooks 的 Antigravity hook 条目
- **~/.claude/settings.json & ~/.claude/hooks.json**（动作：`surgical_json_patch`）：仅剔除包含 .orca 或 orca 的 hook/plugin 条目，禁止整文件删除
- **~/.codex/config.toml**（动作：`surgical_toml_patch`）：仅移除 [projects."~/.orca/bots"] 及其相关 trust 表项，完整保留其余 Codex 配置
   - 修改任何 JSON/TOML 前必须已纳入步骤 3 的归档，并在修改后立即校验 JSON/TOML 语法有效。

6. **清理残留与软链并做零残留取证核验**：
   - 清理失效 `Singleton*` 软链、应用缓存/日志/Preferences（含 `ByHost`），移除清空后的应用父目录（禁止跟随符号链接删除外部目录）。
   - 执行零残留核验：
     - `pgrep -fl -i 'orca|stablyai' || echo 'NO_ORCA_PROCESS'`
     - `ls -la ~/Library/LaunchAgents /Library/LaunchAgents /Library/LaunchDaemons 2>/dev/null | grep -iE 'orca|stablyai' || echo 'NO_ORCA_LAUNCHD'`
     - `which orca || echo 'NO_ORCA_CLI'`
     - `grep -rn -i 'orca' ~/.codex/hooks.json ~/.codex/config.toml ~/.gemini/config/hooks.json ~/.claude/settings.json ~/.claude/hooks.json ~/.agents/skills 2>/dev/null || echo 'NO_ORCA_INJECTION'`
     - `ls -la ~/Library/Application\ Support/orca ~/.orca 2>/dev/null || echo 'NO_ORCA_APPDATA'`
   - 汇报清单：归档路径与完整性校验结果、会话导出包位置（如有）、已移除文件与注入条目数量、保留的受保护目录，以及零残留复检输出。
```
