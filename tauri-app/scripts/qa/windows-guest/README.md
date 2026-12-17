# Windows 真实卸载回归

这些脚本只用于单独的 VMware Workstation 测试机，不进便携 ZIP。普通产品试用仍使用项目根目录的「npm run test:portable」，该检查在卸载确认处取消。

## 隔离边界

- 使用全新的 Windows 11 x64 磁盘和标准用户。虚拟机仅挂一个 80 GiB 的 VMware 虚拟硬盘，关闭网卡、共享文件夹、剪贴板、拖放和 USB。严禁映射宿主机硬盘或用户目录。
- 每台机器用一个随机的 12 位小写十六进制编号。虚拟机显示名和 Windows 计算机名均为 AIC-QA- 加编号前 8 位。先让虚拟机生成 UUID，再准备介质。测试账户为「验收用户」，不得加入管理员组。
- 配置 COM1 输出到独立日志文件，运行时通过只读光盘传入 ZIP 和测试代码。每轮从干净关机快照还原，使用新日志文件。不要把日志、临时证书或测试目录打进软件包。
- 客体脚本核验虚拟硬件、UUID、机器名、介质、专用账号、网卡和磁盘。每次确认前，检查清单中的来源、版本、实际路径或包标识和操作令牌。Windows Installer 对话框只允许处理来自本次 AI Cleaner 进程、目标为本次 MSI 产品代码的卸载命令。
- 测试签名只用于自建 MSIX。证书在测试机内生成，私钥不可导出，只有该虚拟机信任测试证书。产品规则签名和主程序签名都不参与。
- 不满足检查时请修复测试环境。不要降低身份检查，也不要通过改写本机环境变量模拟隔离。

## 准备只读光盘

在宿主机上使用 PowerShell 7 和 VMware Workstation 自带的 mkisofs。以下三份原始文件放入一个专用目录。compose.ps1 在打包前核对摘要，只复制明确列出的文件。

| 文件名 | 固定来源 | 用途 |
| --- | --- | --- |
| node.zip | [Node.js 24.14.0 Windows x64](https://nodejs.org/dist/v24.14.0/node-v24.14.0-win-x64.zip) | 离线 npm 和界面测试 |
| wix.nupkg | [WiX 3.14.1](https://www.nuget.org/packages/WiX/3.14.1) | 在虚拟机中生成当前用户或所有用户 MSI |
| sdk.nupkg | [Windows SDK BuildTools 10.0.26100.9457](https://www.nuget.org/packages/Microsoft.Windows.SDK.BuildTools/10.0.26100.9457) | 在虚拟机中打包和签名测试 MSIX |

设 $vmx 为新建测试机的 .vmx 路径，$inputs 为工具目录，$run 为上述唯一编号，$version 为 dist 中的版本号。从项目根目录执行下列构建命令。输出 ISO 路径必须尚不存在。

~~~powershell
$make = '.\scripts\qa\windows-guest\compose.ps1'
$job = @{ VmConfig=$vmx; Inputs=$inputs; RunId=$run; Version=$version }
& $make @job -Mode provision -Iso "$inputs\provision.iso"
& $make @job -Mode full -Width 1280 -Height 800 -Iso "$inputs\full.iso"
& $make @job -Mode msi -Width 1280 -Height 800 -Iso "$inputs\msi.iso"
& $make @job -Mode machine -Width 1280 -Height 800 -Iso "$inputs\machine.iso"
& $make @job -Mode msix-lock -Width 1280 -Height 800 -Iso "$inputs\msix-lock.iso"
& $make @job -Mode msix-lock -ExclusiveManifest -Width 1280 -Height 800 -Iso "$inputs\msix-exclusive.iso"
& $make @job -Mode extended -Width 1280 -Height 800 -Iso "$inputs\extended.iso"
& $make @job -Mode keyboard -Width 1280 -Height 800 -Iso "$inputs\keyboard.iso"
& $make @job -Mode portable -Width 1920 -Height 1080 -Scale 125 -Iso "$inputs\portable.iso"
& $make @job -Mode startup -Width 1920 -Height 1080 -Scale 150 -Iso "$inputs\scale150.iso"
& $make @job -Mode full -Width 1920 -Height 1080 -Scale 200 -Iso "$inputs\scale200.iso"
& $make @job -Mode storage -Width 1280 -Height 800 -Iso "$inputs\storage.iso"
~~~

仅在该测试虚拟机内，以管理员身份将准备盘的文件复制到 C:\Windows\AIC-Lab，运行该目录的 provision.ps1。它只创建已签名的样本和升级包，样本此时尚未注册。确认 sample.json 已生成，在标准用户未运行过 AI Cleaner 的状态保存关机快照。不要在其他电脑运行准备脚本。

## 执行和判读

1. 恢复干净快照，接入完整测试盘，以标准用户进入桌面并执行光盘根目录 test.cmd。脚本先验 ZIP 和 EXE 摘要，在包含中文和空格的目录完整解压，启动并正常关闭两次。随后只为两个测试进程分别指定空的运行时目录和镜像中没有的 Edge Beta 通道。前者应提示检查指定目录，后者应提示安装运行时。二者都需要原生中文错误框，关闭后应返回非零退出码。测试不会卸载 WebView2，不能把它计为真实缺失运行时的机器。
2. 窗口测试通过本机回环地址操作原版 WebView2。每一类都真实选中样本、打开确认、验证取消，再通过界面启动卸载。测试脚本不会另外调用卸载命令来制造成功。对照系统登记、标记文件、MSI 产品状态、MSIX 包系列、npm 前缀和命令入口，确认其他安装没有消失。
3. npm 包在虚拟机内离线构建，用 @openai/codex 这个标识触发产品本地规则。它不包含真实 Codex 代码，不连接账号。合成会话、配置和凭据均与用户数据隔离。由 .NET 独立读取 ZIP，逐项核对 SHA-256，再核对恢复目录、现有配置及未勾选文件。
4. 各模式均可指定缩放比例。出现 guest-restart-needed 后只重启测试机，保留本次虚拟磁盘，在同一标准用户下再次运行。以窗口实际 DPI 和工作区边界为准。当前系统完全没有自定义缩放设置时，初始化后同样需要重启。
5. 宿主机可随时只读查看串口日志。测试完成后指定尚不存在的输出目录，以保存 JSON 记录和截图压缩包。读取器只保存数据，不执行回传内容。核对 finished、失败项、窗口边界和回传摘要。结果只适用于对应 ZIP 及测试环境。

~~~powershell
node .\scripts\qa\windows-guest\results.mjs $serialLog
node .\scripts\qa\windows-guest\results.mjs --check $serialLog
node .\scripts\qa\windows-guest\results.mjs $serialLog $evidenceDir
node --test .\scripts\qa\windows-guest\results.test.mjs
~~~

## 0.5.0 增补项目

- 所有启动轮次都按窗口所属进程核对标题。主窗口为「AI Cleaner · 卸载 AI 工具」，WebView2 不可用时的原生错误框为「AI Cleaner」。
- machine 模式只测试新生成的所有用户 MSI。受测客户端仍由标准账户启动。出现 Windows 授权提示时，核对本次样本的产品代码、安装范围及来源，只用专属测试机账号授权安装。先验证安装器确认框取消。若继续卸载时出现提权提示，先拒绝并检查原件，再用专属测试管理员重试。日志分别记录确认框取消与权限取消。系统未弹出权限提示时勿将普通取消记作权限取消。
- msix-lock 模式只在本轮签名样本的 LocalState 下创建测试数据，同时用只读句柄打开该样本的清单。确认卸载后检查 Windows 实际登记、界面反馈和残留的原始字节。如果系统拒绝，松开占用后重试。仅在出现卸载错误并确认样本仍登记时记为 msixRejected。系统可能成功注销并延迟清理文件，此时只能记为 msixInUse。使用 -ExclusiveManifest 可以从干净快照再测一次独占读取。两轮都不写入 WindowsApps。日志中的 events 只提取本次包对应的事件编号和状态码。列表为空时，不能认定系统报告了错误。
- extended 模式在一次性 80 GiB 虚拟磁盘中预留 256 MiB 独立 NTFS 分区。卷标为 AICQA 加本次编号前八位，根目录 fixture-id.txt 只含完整的十二位编号，不能使用 C 盘或共享目录。脚本核对卷标、容量、编号和测试目录，写入过程中在这个卷上耗尽可用空间，检查源文件哈希和零个半成品。另用系统文件夹选择器查看移动过的 ZIP，取消一次、另选恢复位置并核对原目录、已有文件和设置。测试先在临时配置内创建标准桌面、文档和下载目录。目录选择器测试仅在预期进程与窗口标题匹配时查找目标输入框和按钮，写入白名单内的合成路径并回读，再确认或取消。
- keyboard 模式使用仅有清单文件的 npm 样本。看到 keyboard-ready 后，在该虚拟机的 AI Cleaner 窗口按 Ctrl+F，输入 codex，再按 ↓。出现 keyboard-picked 后按 F5，等到 keyboard-refreshed 再按 Esc。核对选择、安装身份、搜索词和键盘焦点。脚本只观察受测窗口中这几个按键，不发送系统按键。
- 在本机只读测量启动时间可使用 `node scripts/qa/startup.mjs <旧版exe> 6 --compare=<新版exe>`。追加 `--reuse-webview` 会为每个版本复用独立的临时 WebView2 目录。首轮建立配置，后续轮次才算复用。分别统计列表首批行、所有安装可搜索和权限核对结束，包含窗口初始化与调试端口连接时间。不会运行卸载程序。若电脑上已有 Codex，可另行运行 `node scripts/qa/startup.mjs <新版exe> 3 --search-codex` 检查扫描时的选择和刷新。输入检查增加了脚本操作时间，应当与启动数据分开统计。

## 判定细节

不带参数选项时只显示最近的串口事件。加上 --check 会只读复核整轮记录、回传摘要和构建产物，在某项不符合预期时返回非零状态。给出一个新的证据目录时还会创建 guest-log.json 和 screens.zip。可以对已归档的 serial.txt 重复运行 --check，不会启动程序、访问测试机或执行卸载。

- MSI 使用 Installer 的 ProductState、AssignmentType、安装目录和标记文件独立复核。卸载注册表分支只用于定位记录，不能代替安装范围。确认弹窗需要匹配本次进程的父子关系、系统 msiexec 路径和完整产品代码。
- EXE 样本包含普通卸载、升级后旧确认、返回成功但注册项仍在、主进程先退出而子进程等待 6 秒后移除等情形。检查标记文件、安装记录和执行回执，防止只看返回码或重复执行。
- msi 模式用于单独调试 Windows Installer，覆盖启动、MSI 和非目标清单。需要重新运行 full 模式后才能记录整包验收。窗口自动化只对本轮测试产品操作，遇到无法确认的按钮不会继续。
- portable 模式在标准用户虚拟机里复核中文检索、确认默认取消、设置、Codex 和 Claude Code 备份及恢复、损坏记录和大文件取消。该模式需要项目 package.json 与测试包版本一致。只读介质包含原始脚本和完整 ZIP。为兼容 Windows 版 mkisofs，额外的散文件参照组用 guide.txt 存放中文说明，进入客体后恢复原文件名。脚本先验证原始 ZIP 的 SHA-256，独立解压并逐字节核对四个文件，再测试两个配置的实际恢复结果。
- 物理窗口的 DPI 使用 GetDpiForWindow，实际边界使用 DwmGetWindowAttribute。便携回归脚本里的两个模拟视口只作布局补充，不计作 Windows 缩放实测。
- storage 模式独立验证“只备份”。它只在一次性测试机的合成用户目录中准备数据，不安装或卸载软件。用 [NTFS 稀疏文件](https://learn.microsoft.com/en-us/windows-server/administration/windows-commands/fsutil-sparse)触发真实容量预检，先核对稀疏属性，不填满磁盘。另建拒绝写入的空目录、预览后损坏的配置和[临时盘符](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-definedosdevicew)。仅在 Q 盘未使用时建立，在核对专属标记并精确匹配目录后撤销映射，用于验证提交时目标不可达。它不模拟 USB 写入途中断电。最后生成 128 MiB 随机数据，用长中文路径进行完整备份、校验与恢复。逐项比较源文件、ZIP 和恢复副本。
- 完成后读取器在宿主机对照项目 dist 里的 ZIP 和 EXE 摘要。当前文件与客体启动时的任一摘要不同，artifactMatches 即为 false。保存原始事件和截图不代表验收通过。请同时核对 mode 和 complete。
- 0.4.1 及以后要求同时满足两次退出、窗口工作区和实测 DPI、两种原生错误提示以及串口回传 ZIP 的 SHA-256。完整轮次还要求八个用例、独立备份恢复和非目标清单核对全部通过。存储专项另检查四次保留原件、大文件恢复及非目标清单。以 mode 和 complete 为准，未执行项目的标志也会是 false。native- 开头的 PNG 只采集指定虚拟机内前台测试进程的窗口区域，保留 Windows 标题栏。历史失败轮次保留原始事件，启动专项不能代替完整测试。
- 0.5.0 的两次启动都要核对窗口标题「AI Cleaner · 卸载 AI 工具」。`full` 和 `msix-lock` 还要求 `checkedMsix` 为真。逐次比对清单的读取状态与权限记录，核对展示项的包系列、版本和卸载授权。完整轮次要分别见到升级前后的两个标识，缺少权限记录或存在未核实的来源时不能算通过。
- `machineMsi` 代表所有用户安装、取消和移除的基本结果。只有 `machineUacDeclined` 也为真时，才能报告额外覆盖了在系统权限提示处拒绝授权、样本登记与文件都保留的情况。取消 Windows Installer 的普通确认窗口不等于拒绝提升权限。
- 可以在项目根目录执行 `node --test scripts/qa/windows-guest/results.test.mjs` 检查判定逻辑。只读取合成记录，不会启动虚拟机，也不代替真实安装和卸载。
- 证据中的 JPG 和 PNG 只包含隔离环境中的界面。清单对照使用完整注册标识的摘要，仅对新增项记录简短名称。读取器不会把测试程序、签名私钥或真实会话打入证据。不要在真实用户桌面使用本脚本。

测试结束后关机并还原干净快照。保留版本、摘要和必要的合成证据即可，不向外分发系统镜像、证书或测试用户配置。
