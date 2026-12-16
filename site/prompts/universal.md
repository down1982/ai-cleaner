# AI Cleaner 通用生态安全卸载提示词（任意本机应用）

> 统一跨平台云端档案：https://down1982.github.io/ai-cleaner-rules/v2/dossiers/latest.json  
> Pages 档案镜像：https://down1982.github.io/ai-cleaner/data/dossiers.json  
> 官方 Agent Skill：https://down1982.github.io/ai-cleaner/skill/SKILL.md  
> Agent 导航文件：https://down1982.github.io/ai-cleaner/llms.txt  
> Windows 签名规则清单：https://down1982.github.io/ai-cleaner-rules/v1/rules/windows/stable/manifest.json

当你要卸载本机任意 AI 应用或桌面软件（即使尚未下载 AI Cleaner 客户端），可直接把以下提示词复制给你的 AI Coding Agent（Codex / Claude Code / Antigravity / Cursor 等）：

```markdown
请帮我彻底、安全地卸载本机的 **<目标应用名>**（若知晓可补充 Bundle ID / npm 包名 / 安装路径：<可选项>），并按以下 AI Cleaner 安全规范执行，严禁直接粗暴 `rm -rf`：

1. **先联网核对最新档案（如本机无网可跳过并按本地实测扫描）**：
   - 优先读取 `https://down1982.github.io/ai-cleaner-rules/v2/dossiers/latest.json`（或备用 `https://down1982.github.io/ai-cleaner/data/dossiers.json`）中是否有该应用的最新生态档案（重点关注会话目录、后台守护进程、跨 Agent 注入 hooks/skills 与保护红线）。
2. **只读盘点与防误删红线**：
   - 自动识别当前 OS（macOS / Windows），盘点：主程序、后台进程与 LaunchAgent/LaunchDaemon/计划任务、Application Support / AppData 数据与缓存、CLI 软链/npm/MSIX、以及向 `~/.agents/skills`、`~/.codex`、`~/.claude`、`~/.gemini` 注入的配置。
   - **绝对红线**：遇到含 `.git` 的用户源码工作区、OAuth/API 凭据、多工具共享目录或无关用户脚本，一律跳过删除并在报告中明示。
3. **先停止进程与守护服务**：
   - 卸载与归档前，先停止目标进程并 `bootout` / 禁用自启项，防止 SQLite WAL/SHM 写入损坏或卸载后进程复活。
4. **先统一归档并校验，再执行删除**：
   - 不管原文件在系统何处，统一先归档压缩到 AI Cleaner 自有备份目录（macOS: `~/Library/Application Support/AI Cleaner/Backups/`，Windows: `%LOCALAPPDATA%\AI Cleaner\Backups\`），包内写入记录 `originalPath` 与 `sha256` 的 `manifest.json`，通过 `unzip -t` / 校验后再删除原文件。
   - 如存在本地会话、记忆库或重要配置，另行导出纯会话备份包到用户 `Downloads` 目录。
5. **外科手术修补共享配置，清理软链与空壳目录**：
   - 宿主共享配置文件（如 `hooks.json`、`config.toml`、`settings.json`）只能用结构化解析剔除目标应用条目并验证语法有效，绝不整文件删除。
   - 不跟随软链删除目标外文件，清完子项后安全移除空的应用父目录。
6. **卸载后零残留核验**：
   - 复检进程、自启项、CLI 命令、全局包与遗留目录均清零，并输出完整执行报告（归档 ZIP 路径、校验结果、清理明细、受保护跳过项）。
```
