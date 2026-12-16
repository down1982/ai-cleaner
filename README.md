# AI Cleaner

AI Cleaner 是面向 macOS 与 Windows 的 AI 应用安全卸载、残留清理与归档恢复工具，同时提供**免下载客户端**的在线档案工作台与 Agent 技能。

---

## 无需下载客户端：GitHub Pages 生态档案与 Agent 技能

可直接通过网页或 CLI Agent 使用 AI Cleaner 的最新应用档案（覆盖 Orca、Codex、Claude、Antigravity、Cursor、Windsurf、OpenClaw、OpenCode 等 23 款 AI 应用 + 任意自定义应用）：

- **在线档案与一键卸载/恢复提示词工作台**：https://down1982.github.io/ai-cleaner/
- **统一跨平台云端档案（v2 JSON）**：https://down1982.github.io/ai-cleaner-rules/v2/dossiers/latest.json
- **Agent 导航索引（`llms.txt`）**：https://down1982.github.io/ai-cleaner/llms.txt
- **安装官方 `ai-cleaner` Agent Skill**（兼容 Codex / Claude Code / Antigravity）：

```bash
mkdir -p ~/.agents/skills/ai-cleaner && \
  curl -fsSL https://down1982.github.io/ai-cleaner/skill/SKILL.md -o ~/.agents/skills/ai-cleaner/SKILL.md
```

---

## macOS 桌面端与 CLI（`tauri-app` · Tauri + Rust）

位于 [`tauri-app/`](tauri-app/) 的 Tauri v2 + Rust 客户端已适配 macOS：

1. **先停止再统一归档（`schema: 2` + SHA-256 校验）**：不管原文件位于 `.app`、`~/Library/Application Support`、`~/.orca`、`~/.codex`、`LaunchAgents` 还是跨 Agent 共享配置中，卸载前全部按原始绝对路径映射归档至 `~/Library/Application Support/AI Cleaner/Backups/`，逐文件校验 SHA-256 后再清理。
2. **安装时一次性特权助手授权**：通过 `com.eyelocal.aicleaner.helper` LaunchDaemon 完成一次授权后，后续清理系统目录软链/App 无需重复弹窗。
3. **8 大 AI 生态深度扫描 + 外科手术配置修补**：原生覆盖 `orca`、`codex`、`claude`、`cursor`、`windsurf`、`openclaw`、`opencode`、`antigravity`；仅剔除目标应用注入 `~/.codex/hooks.json`、`~/.codex/config.toml`、`~/.claude/settings.json`、`~/.gemini/config/hooks.json` 的条目，自动跳过含 `.git` 的工作区与敏感凭据。
4. **`ai-cleaner-cli` 子命令**：

```bash
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" helper-status
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" scan orca
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" export-sessions orca --out ~/Downloads/orca-sessions.zip --stop-first
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" uninstall-and-clean orca --confirm
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" list-backups
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" verify <归档.zip>
"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" restore <归档.zip> [--only hooks.json] [--in-place --confirm]
```

> 本地从源码测试与构建：
> ```bash
> cd tauri-app/src-tauri
> cargo test --locked
> cargo build --release --locked --bins
> ```

---

## Windows 便携卸载工具

AI Cleaner 在 Windows 侧列出已登记的桌面应用和当前用户的 MSIX 应用，启动适用的卸载入口，再核对 Windows 的实际安装登记。它也可以归档、验证和导出受支持的应用数据。

### 下载与启动

从 [GitHub Releases](https://github.com/down1982/ai-cleaner/releases) 下载 ZIP 和同名的 `.sha256` 文件。在 PowerShell 中比较下面两条命令输出的 SHA-256。

```powershell
Get-FileHash .\AI-Cleaner-0.2.2-windows-x64.zip -Algorithm SHA256
Get-Content .\AI-Cleaner-0.2.2-windows-x64.zip.sha256
```

解压整个 ZIP，然后双击 `AI-Cleaner-GUI.exe`。请保留同目录下的 `_internal`，以普通用户身份运行。支持 Windows 10/11 x64 和本机固定 NTFS 卷。发布程序未做 Authenticode 签名，Windows 可能显示 SmartScreen 提示。

### 卸载应用

1. 在 **已安装应用** 中按应用名称、发布者、类型或版本搜索。单击列标题排序，按 F5 刷新。登记大小由安装程序提供，可能为空或与磁盘占用不同。
2. 选择一项并点 **卸载所选应用**，核对应用和卸载入口后确认。厂商或 Windows 可能另行要求确认。若打开的是 **Windows 卸载列表**，在该界面中选择应用并完成操作，再回来刷新。
3. 程序刷新安装记录并显示取消、失败、等待完成或已核对移除等结果。某些厂商启动器会提前退出，等待厂商窗口完成后再次刷新。Windows Installer 若要求重启，请在重启后打开 AI Cleaner 并刷新。工具会保留待复核记录，并再次检查实际安装登记。
4. 登记消失后，在 **卸载残留** 查看路径、归属、大小和处理方式。可以单选或用 Ctrl、Shift 多选可清理的文件。**备份并清理所选** 会再次要求确认。

| 应用类型 | 卸载入口 | 残留处理 |
| --- | --- | --- |
| 桌面 MSI | 用 Windows Installer API 核对产品代码、名称和安装范围，再启动系统 `msiexec` | 只读检查合适的安装目录，显示登记线索及可测量的大小 |
| 其他 Win32 | 支持位于合适应用目录内、无参数、签名与登记发布者一致的独立卸载器。其他入口交由 Windows 卸载列表处理 | 桌面登记无法证明文件的独占归属。登记重叠、共享位置和其他归属不明数据会跳过清理 |
| MSIX / AppX | 处理当前用户受支持的主包及捆绑包。受保护、开发模式或目标存在歧义的包不可在工具中卸载，框架和资源包不单独列出 | 在包注册消失后，只扫描精确包系列目录内的专属状态文件 |

工具不会执行注册表里任意命令、静默卸载参数或脚本，也不会自行提升权限。Windows 负责系统界面中的权限和确认请求。列表涵盖本机和当前用户的可见桌面卸载登记。没有登记的便携应用、其他账户的包和系统组件不在支持范围。登记消失说明 Windows 已移除对应登记，磁盘内容仍需单独检查。

### AI 应用数据与备份

| CLI 标识 | 应用 | 专属包系列目录 |
| --- | --- | --- |
| `codex` | OpenAI Codex 桌面版 MSIX，同包也可显示为 ChatGPT | `%LOCALAPPDATA%\Packages\OpenAI.Codex_2p2nqsd0c76g0` |
| `claude` | Claude Desktop MSIX | `%LOCALAPPDATA%\Packages\Claude_pzs8sxrjxfjjc` |

从 AI Cleaner 卸载上表的 MSIX 时，请先完全退出应用。工具在调用 Windows 卸载前归档并验证可访问的专属状态文件。已经卸载的 Codex 和 Claude 也可在 **卸载残留** 中独立扫描。Windows 卸载普通 MSIX 时可能自行移除包数据，残留页只会列出实际仍存在的文件。

MSIX 扫描范围为精确包系列目录下的 `LocalState`、`LocalCache`、`RoamingState` 和 `Settings`。项目目录、通用模型目录、`%USERPROFILE%\.codex`、`CODEX_HOME`、`%APPDATA%\Claude` 和其他用户的数据均排除。包已重新注册、检测到相关进程、路径异常、硬链接、备用数据流、文件被占用或无法核对状态时，程序中止操作。每个包最多处理 2,048 个文件、2,048 个目录、32 层相对路径和 2 GiB 数据。

残留页会说明已检测到的安装状态、运行进程或文件占用。进程枚举失败会显示 Windows 错误，并阻止预览或清理。

清理前，工具重新核对文件身份、属性和目录清单。ZIP 写入磁盘后，工具重新读取清单并逐文件验证 SHA-256 和 ZIP CRC，再通过原文件句柄清理所选文件。清理若中途停止，完整且已验证的 ZIP 会保留。请在扫描和清理期间避免启动、重装或更新目标应用。

备份位置为 `%LOCALAPPDATA%\AI Cleaner\Backups`。ZIP 未加密，可能含会话、凭据或配置。**备份与恢复** 页可以验证 ZIP 或把内容导出至 `%LOCALAPPDATA%\AI Cleaner\Restored` 下的新目录。导出不会覆盖当前应用数据。应用版本、云端状态、Windows 权限和 DPAPI 绑定的凭据可能影响应用内重新导入。原有版本的 Codex、Claude 备份仍可验证和导出。

### Windows 命令行

原有命令通过 `AI-Cleaner.exe` 保留。在解压后的文件夹中打开 PowerShell。

```powershell
.\AI-Cleaner.exe scan
.\AI-Cleaner.exe clean codex
.\AI-Cleaner.exe clean claude
.\AI-Cleaner.exe verify '<备份文件名>.zip'
.\AI-Cleaner.exe restore '<备份文件名>.zip'
```

`clean` 仅处理已卸载的指定 AI 应用。核对预览后输入 `CLEAN codex` 或 `CLEAN claude`。直接按 Enter 取消。若备份已移动，先将其复制回 `Backups` 目录。

### Windows 开发与发布

使用 x64 Windows 和 64 位 Python 3.14。

```powershell
python -m venv .venv
.\.venv\Scripts\python.exe -m pip install -r requirements-build.txt
.\.venv\Scripts\python.exe -m unittest discover -s tests -v
.\.venv\Scripts\python.exe scripts\build_release.py
```

Windows CI 测试合成注册、卸载结果、归档和清理。打包步骤校验 ZIP 清单，并从解压后的 CLI 和实际图形窗口运行合成冒烟测试。测试不卸载宿主机的已安装应用。

设置 `ai_cleaner/__init__.py` 中的版本，合并且 CI 通过后推送 `v<版本>` 标签。标签工作流构建 ZIP、生成 SHA-256 并创建 GitHub 草稿。下载草稿的 ZIP 和摘要，核对 SHA-256，再运行 `python scripts\build_release.py --check <ZIP>`。通过后发布草稿。
