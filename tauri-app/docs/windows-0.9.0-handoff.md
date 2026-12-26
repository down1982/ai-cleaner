# AI Cleaner 0.9.0 候选版交接

卸载 AI 工具

分支为 `handoff/windows-0.9.0-rc`，基于 [e62d74e](https://github.com/down1982/ai-cleaner/commit/e62d74eaa108e031909ecbd1ae130bd8a7963b6e)。这是开发交接，尚未发版。以代码和本页的验证范围为准。仓库中 0.5.0 的截图和虚拟机记录只适用于旧版本。

## 从这里接手

在空目录旁拉取独立副本，保留已有开发目录和工作中的改动。

```powershell
git clone --branch handoff/windows-0.9.0-rc https://github.com/down1982/ai-cleaner.git ai-cleaner-rc
Set-Location ai-cleaner-rc
git status --short --branch
git rev-parse HEAD
Set-Location tauri-app
```

在各台设备上记录实际提交、系统版本、架构和工具链。所有设备对照同一提交验证。先检查 [技术参考](../../AGENT.md) 和 [Windows 隔离测试说明](../scripts/qa/windows-guest/README.md)。无需传递个人资料目录、会话、签名私钥或虚拟硬盘。

## 现有改动

- Windows 桌面端和 CLI 共用会话判定，兼容没有分类标签的 Codex 会话、归档会话、Claude Code 项目和历史记录。会话默认保留。命令行确认清理不等于同意移除会话，只有显式指定 `--remove-sessions` 才选择会话。冲突参数会被拒绝。
- 默认保留指不清理原件。卸载后清理计划中未勾选的可备份文件仍可能写入未加密的 ZIP。界面标明“仅备份”。第三方卸载器也可能自行移除数据，重要会话应在卸载前另行备份。
- Windows 两个入口共用已核对的卸载命令及退出状态判断。CLI 停止按安装目录强制结束进程，取消、失败、需要重启时不进入后续清理。仅有云端识别标签不能授权 Croli 深度清理。
- 调整了 Rust 格式、Clippy 报告的问题和虚拟机中的选择断言。增加本地更新签名密钥匹配检查，兼容 Windows 应用虚拟化目录。

## 已验证

在 Windows x64 GNU 工具链下完成 Rust 格式检查、JavaScript 语法检查及发布配置的 Clippy 严格检查。使用 `custom-protocol`、锁定依赖和离线缓存运行库与二进制测试，84 项库测试和 4 项 CLI 测试通过，另有 7 项按默认设置忽略。测试数据为合成样本。原签名机已通过 `npm run client:check-key`，仅确认密钥与内置公钥相符。

当前提交尚未完成便携成品、安装器、签名清单、虚拟机真实卸载及跨平台验收。先前的图形测试 ZIP 和单独补丁均早于本分支。后续请从此分支重新构建。

## 待验证

1. **Windows 主控机**　在新副本的 `tauri-app` 目录执行以下命令，先检查再生成候选包。当前发版脚本只运行库测试，因此保留独立的二进制测试步骤。

   ```powershell
   npm.cmd ci
   Push-Location src-tauri
   cargo.exe fetch --locked --target (rustc.exe --print host-tuple)
   cargo.exe fmt --all -- --check
   cargo.exe clippy --release --locked --features custom-protocol --all-targets -- -D warnings
   cargo.exe test --release --locked --features custom-protocol --lib --bins
   Pop-Location
   npm.cmd run release:windows -- --smoke
   npm.cmd run test:portable
   ```

   每步通过后再继续。另按 [安装范围说明](windows-installation.md) 生成 NSIS 安装包，核对当前用户、所有用户、自定义路径与取消授权。核对便携包、安装包和 CLI 的来源、版本、运行依赖及 SHA-256。

2. **独立验证机**　优先在可还原的 Windows 虚拟机中测试。若验证机运行 Linux，可分别执行原生 Rust 测试和跨平台打包检查。真实卸载仅限离线、无共享文件夹的一次性 Windows 测试机内的自制样本。日常电脑不运行带有实际卸载行为的脚本，也不批量运行 `--ignored`。

   - 先复核 `scripts/qa/windows-guest` 中沿用旧版本号的截图、标题及权限判定条件，补上 0.9.0 的对应检查。验证会话默认保留及显式选中后校验、清理、恢复的流程。
   - 覆盖 EXE、MSI、MSIX 和 npm。另为 WinGet、Scoop、pnpm、Yarn Classic、Bun 准备独立样本，先核对所属管理器和真实安装范围。仅模拟识别不能算作真实卸载通过。
   - 验证安装变更、目录联接、多个安装共用数据、文件占用、空间不足、损坏 ZIP、取消授权、恢复到新目录。逐项比对样本原件、非目标软件登记和恢复文件摘要。

3. **Mac**　按 [macOS 工作流](../../.github/workflows/macos.yml) 在同一提交上验证编译、单元测试、GUI、CLI、会话备份和恢复。使用合成配置和隔离的目标目录，保留用户现有应用、会话、配置与后台服务。Windows 测试结果不能代替 macOS 验证。

4. **本地更新和试用准备**　用只读的 `node rules-api/release.mjs --verify-only` 核对 Windows v1 规则。验证在线、断网、坏签名和空缓存。检查版本说明、网站入口和实际发布文件的一致性。准备简短的首次试用指南与反馈模板。

   客户端更新签名、识别规则签名和 Windows 代码签名各自独立。新设备没有原密钥是正常情况。不要初始化替代密钥或改动生产公钥。最终包确认后，由原签名环境按 [更新说明](客户端更新.md) 在本地准备、验签并通过回环测试校验同一 ZIP。发布前另核实 Windows 代码签名、时间戳及正式通道可用性。

交付时记录各平台的通过项、失败项和未覆盖范围。只保留已脱敏的截图和摘要。合并、发布、更新线上规则和邀请外部试用均另行确认。
