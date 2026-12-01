# AI Cleaner

AI Cleaner 是 Windows 中文命令行工具。它为已卸载 AI 应用的专属 MSIX 残留创建本地备份、逐文件验证备份，再按确认过的清单清理。适用于使用本地固定 NTFS 磁盘的 Windows 10/11 x64。下载包内含运行时，使用普通用户账户运行。

## 下载和使用

从 [GitHub Releases](https://github.com/down1982/ai-cleaner/releases) 下载 `AI-Cleaner-<版本>-windows-x64.zip` 及同名 `.sha256` 文件，可用 PowerShell 核对摘要。

```powershell
Get-FileHash .\AI-Cleaner-0.1.0-windows-x64.zip -Algorithm SHA256
Get-Content .\AI-Cleaner-0.1.0-windows-x64.zip.sha256
```

解压整个 ZIP，在解压后的 `AI-Cleaner` 文件夹打开 PowerShell。请将 EXE 与 `_internal` 文件夹放在一起。首版 EXE 未做 Authenticode 签名，Windows 可能显示 SmartScreen 提示。

```powershell
.\AI-Cleaner.exe scan
.\AI-Cleaner.exe clean codex
.\AI-Cleaner.exe clean claude
```

`scan` 显示可处理的文件、字节数及安全检查识别出的跳过原因。每次 `clean` 都重新列出所选产品的文件。确认已卸载对应应用后，输入屏幕上的 `CLEAN codex` 或 `CLEAN claude`。直接按 Enter 取消。数据核验失败或路径异常时，工具会停止处理该产品。

## 支持范围

| 软件标识 | Windows 产品 | 专属包目录 |
| --- | --- | --- |
| `codex` | OpenAI Codex 桌面版 MSIX，同包也可显示为 ChatGPT | `%LOCALAPPDATA%\Packages\OpenAI.Codex_2p2nqsd0c76g0` |
| `claude` | Claude Desktop MSIX | `%LOCALAPPDATA%\Packages\Claude_pzs8sxrjxfjjc` |

扫描范围是每个指定包目录内的 `LocalState`、`LocalCache`、`RoamingState` 和 `Settings` 中的普通文件。其他软件包、外部位置和数据归属不明的位置直接排除，包括 `%USERPROFILE%\.codex`、`CODEX_HOME`、`%APPDATA%\Claude`、通用模型目录、项目目录和其他用户的配置文件。

包名称和路径依据 [OpenAI 部署说明](https://learn.chatgpt.com/docs/enterprise/windows-deployment)、[Codex 包路径记录](https://github.com/openai/codex/issues/39195)、[Claude 部署说明](https://support.claude.com/en/articles/12622703-deploy-claude-desktop-for-windows)、[Claude 包标识记录](https://github.com/anthropics/claude-code/issues/26073)及 [Microsoft 的应用数据目录说明](https://learn.microsoft.com/en-us/windows/msix/msix-troubleshooting-guide)。

程序依据当前用户的 Windows 包注册查询、可识别的进程和精确的包目录判断是否可以预览，清理前还需要用户确认已卸载。检测失败、存在匹配进程、文件访问冲突、重解析点、NTFS 硬链接或备用数据流等情况会跳过整个产品。每次最多处理 2,048 个文件、2,048 个目录、32 层相对路径和 2 GiB 文件数据。

## 备份和恢复

备份保存在 `%LOCALAPPDATA%\AI Cleaner\Backups` 下。ZIP 的 `manifest.json` 记录产品、包标识、相对路径、大小和每个文件的 SHA-256。文件位于 ZIP 的 `data` 目录内。备份可包含会话、配置、数据库、凭据或缓存。ZIP 未加密，请按敏感数据保管。

1. 记录清理成功时显示的 ZIP 文件名。在 PowerShell 中运行下列命令，将示例文件名替换为实际值。

   ```powershell
   .\AI-Cleaner.exe verify 'codex-实际时间-实际编号.zip'
   .\AI-Cleaner.exe restore 'codex-实际时间-实际编号.zip'
   ```

2. 打开命令输出中的目录 `%LOCALAPPDATA%\AI Cleaner\Restored\<软件>-<编号>`，查看导出的配置或会话文件。如果 ZIP 已移到别处，先复制到 `Backups`，保留原件。
3. 优先使用应用自带的导入功能。在应用支持直接替换单个数据文件的情况下，请完全退出应用，另行备份新产生的数据，再按该版本的文档手动复制所需文件。每次导出都使用新目录，当前应用数据不会被恢复命令覆盖。

备份保存文件字节和相对路径。应用版本、云端状态、Windows 权限、文件时间、包注册、DPAPI 绑定的凭据和登录状态可能影响重新导入。若中断时已显示备份路径，先运行 `verify`。核验成功的 ZIP 可以用于恢复，包括只清理了一部分文件的情况。

## 清理机制

- 预览后重新打开源文件，核对文件身份、大小、时间、属性及目录清单。打开源文件时拒绝其他读写者申请写入或删除权限。逐层以目录句柄定位，拒绝跟随重解析点。
- 写完 ZIP 后刷新到磁盘，重新读取所有条目，并校验 ZIP CRC、清单及 SHA-256。备份在清理完成前保持打开，防止在核验后被替换。
- 再查包注册与进程状态，复核目录和源文件。按文件句柄清理已备份的文件，保留原目录。删除过程可部分完成，完整且已校验的备份会保留。

请在清理期间勿重装、更新或启动目标应用。进程及包注册是时点检测，Windows 没有提供贯穿备份和清理的包注册事务。只有本地合成数据参与此版本的开发验证。

## 开发和发布

```powershell
python -m unittest discover -s tests -v
python ai-cleaner.py self-test
python -m pip install -r requirements-build.txt
python scripts/build_release.py
```

使用 x64 Windows 和 Python 3.14。Windows CI 运行单元测试、按明确文件清单生成 ZIP、验证 ZIP 并从解压后的 EXE 运行合成冒烟测试。源码和发布测试使用独立临时目录。

发布时先更新 `ai_cleaner/__init__.py` 中的版本，在合并且 CI 通过后推送匹配标签 `v<版本>`。标签工作流生成草稿 Release 和 SHA-256 文件。维护者应下载草稿里的 ZIP，对照 SHA-256，运行 `python scripts/build_release.py --check <ZIP>`，确认包内只有程序、运行库、使用说明和许可证，然后将草稿发布。
