# AI Cleaner

卸载 AI 工具

## 使用和交付

下载 [0.5.0 Windows x64 便携包](dist/AI-Cleaner-tauri-0.5.0-windows-x64.zip)，对照 [SHA-256](dist/AI-Cleaner-tauri-0.5.0-windows-x64.zip.sha256) 核对下载文件。确认来源可信后完整解压，阅读包内的使用说明，再运行 AI-Cleaner.exe。当前主程序尚未做 Windows 代码签名。先在“支持备份”中验证一次会话备份和恢复副本，不需要卸载。

- [首批试用和公开发行检查](docs/发布前验收.md)
- [Windows 桌面界面规范](docs/桌面界面规范.md)
- [0.5.0 虚拟机验收记录](docs/0.5.0-虚拟机验收.md)
- [0.5.0 实测窗口、日志和判定结果](dist/AI-Cleaner-0.5.0-VM-evidence.zip)
- [0.5.0 试用指南与反馈模板](dist/AI-Cleaner-0.5.0-试用资料.zip)
- [上一版 0.4.1 验收记录](docs/0.4.1-虚拟机验收.md)
- [隔离测试环境与真实卸载回归](scripts/qa/windows-guest/README.md)
- [客户端更新与本机签名](docs/客户端更新.md)
- [识别规则签名与部署](rules-api/README.md)
- [微软 WebView2 分发说明](https://learn.microsoft.com/microsoft-edge/webview2/concepts/distribution)

## 0.5.0 操作变化

- 打开软件即可搜索。Ctrl+F 定位搜索，方向键选择，F5 刷新。列表分批显示，来源和权限核对完成后才允许卸载。
- 商店应用的卸载权限未核实时仍可搜索。按 F5 重新检查，此前暂停清理。
- “备份记录”中的“其他目录…”可查看自己过去保存的 ZIP。选择“恢复到新目录…”后，可以另选位置创建副本。默认备份设置不变。
- 按 F1 查看帮助或手动检查便携版更新。程序只会在确认后下载并校验 ZIP，不自动运行。客户端发布通道尚未对外开放。

## 本地构建

在 Windows x64 上使用稳定版 Rust、Node.js 22.13 或更高版本、npm、Windows PowerShell 和 WebView2 Runtime。验证环境使用 Rust 1.97.1、x86_64-pc-windows-gnu、Node.js 24。构建工具链应包含 Rust 文档组件及其许可证文件。

首次开发在项目根目录执行 `npm ci`，进入 `src-tauri` 执行 `cargo fetch --locked --target x86_64-pc-windows-gnu`。使用 MSVC 工具链时将目标换为本机的 Rust 主机三元组。随后可回到项目根目录运行 `npm run dev`。本地开发命令不会发布程序或规则。

| 在项目根目录运行 | 用途 |
| --- | --- |
| `npm run release:windows -- --smoke` | 核对版本、检查 JS 与 Rust、测试、采用生产模式构建、检查签名并打包。解压后用隔离样本验证窗口，成功后移入 dist。 |
| `npm run test:portable` | 重新验证 ZIP、校验文件及版本，解压到含中文和空格的临时目录，再次回归。 |
| `npm run release:windows -- --verify-only` | 只核对已有 ZIP、便携文件夹和 SHA-256。 |
| `npm run release:windows -- --verify-only --require-signed` | 附加 Windows 可信签名和时间戳检查。当前未签名试用包应被拒绝。 |
| `npm run client:verify` | 用独立公钥核对本机准备的客户端更新清单和 ZIP，不发布文件。 |
| `node rules-api/release.mjs --verify-only` | 只验证线上签名规则和摘要，不发布、不读取签名私钥。 |

连网测规则缓存和断网回退时使用 `node scripts/qa/channels.mjs dist/AI-Cleaner-tauri-0.5.0-windows-x64/AI-Cleaner.exe`，只请求公开清单和识别规则。

同版本试用包已存在时，构建默认停止。需要替换自己的未签名试用包时显式添加 `--replace-trial`，旧文件会移至项目的 .tmp/prior-trial-*。请保留发布过的版本号，公开构建采用新版本。构建脚本使用 Cargo 锁文件与离线缓存，缺少依赖时先补齐缓存。

## 验证边界

常规测试和成品回归不调用真实卸载命令。Rust 仅在新建的专用样本目录验证文件的删除和保留。成品回归需要 WebView2 和 Node/npm，短暂连接此测试进程的本地调试端口，使用临时用户目录与独立的 WebView2 配置。窗口测试观察真实 Windows 软件清单，备份和恢复只使用临时样本。请勿运行未筛选的 `--ignored` 测试集合，其中含专用的 npm 卸载集成测试。

工作流程和授权在 `src-tauri/src/workflow.rs`。规则签名只赋予识别标签，不能更改清理权限或执行命令。清单中的文件范围由本地代码约束。生成、校验及逐文件清理由 `clean.rs` 完成，旧版记录和隔离恢复由 `clean/history.rs` 处理。独立备份的计划没有删除权限。

发布命令会按四个文件的白名单创建便携包，核对 Windows 产品版本、PE 架构、加载器摘要、签名、第三方声明和 ZIP 内文件摘要，不会调用云端发布命令。第三方声明从锁定的依赖、本地许可证和微软对应版本的 SDK 生成。更新 WebView2 SDK 时应同批更新加载器摘要及对应声明。
