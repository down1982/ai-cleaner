# AI Cleaner 规则发布

Windows 客户端始终包含 `src-tauri/rules/baseline.json`。配置签名更新的版本每小时在后台检查一次。首次离线时使用内置目录。已验证的缓存可以继续使用至签名有效期结束，此后自动使用内置目录。应用清单、卸载、会话和配置备份都在本机完成。

云端 JSON 只列出 AI 应用 ID 及其 npm 名称、MSIX 包家族或 Windows 名称和发布者。规则包中出现的应用 ID 会替换同 ID 的内置选择器，省略的 ID 沿用内置规则。为某个 ID 发布空选择器可以撤销它的云端分类。清理许可由 Rust 内置的数据范围和卸载结果决定。

## 日常维护

在本项目目录运行以下命令。使用本机的 Node.js、Git 和已登录的 GitHub CLI。

```powershell
node rules-api/release.mjs
```

默认续签 GitHub 上当前版本的规则内容，修订号保持原样。传入新的规则文件时，只在内容变更时递增修订号。

```powershell
node rules-api/release.mjs .\rules-api\windows-catalog.json
node rules-api/release.mjs --verify-only
```

`windows-catalog.json` 是供发布使用的规则目录。发布命令校验输入与已签名的当前版本，从本机签名，核对暂存的 JSON 字节，再向公开规则仓库推送。命令等待正式 HTTPS 清单和规则包通过签名、有效期及 SHA-256 核对。若 Pages 延迟导致验证超时，可以单独运行 `--verify-only` 检查。发布工作在独立的临时 Git 副本中进行。

## 初始化独立部署

使用 Node.js。私钥放在有访问控制的目录中，部署时只上传 `<public>` 下的文件。首次发布建议从内置目录复制规则文件，并为后续发布在规则维护仓库中记录每次匹配变更和样例。

```powershell
node rules-api/publish.mjs keygen D:\private\ai-cleaner-ed25519.pem
node rules-api/publish.mjs publish src-tauri/rules/baseline.json 1 D:\rules-public D:\private\ai-cleaner-ed25519.pem
```

在 HTTPS 主机上提供以下静态 API，或将 `server.mjs` 置于 HTTPS 反向代理后。先上传不可变的规则包，再更新清单。清单建议缓存 60 秒，规则包可以长期缓存，并提供 ETag。

- `GET /v1/rules/windows/stable/manifest.json`
- `GET /v1/rules/windows/stable/revisions/{revision}.json`

清单签名使用 Ed25519，签名覆盖固定域分隔串与 `signed` 字段的 UTF-8 字节。客户端校验包长、SHA-256、日期、规则格式和单调递增修订号。回退时将旧内容发布为较高修订号。续期可为同内容、同修订号重新签名。更换公钥需发布新客户端。

## 正式部署

生产地址为 `https://down1982.github.io/ai-cleaner-rules/v1/rules/windows/stable`。GitHub Pages 从独立规则仓库的 `main` 分支根目录提供静态文件。该仓库设置了 `*.json -text`，确保 Git 提交的文件与签名时的字节一致。

本机发布签名使用 `%USERPROFILE%\.ai-cleaner-release\signing\rules-ed25519.pem`。日常发布签名有效期为 30 天。私钥单独保存在有访问控制的本机目录中，GitHub 只接收公开清单和规则包。

## 构建与验证

默认构建从 `src-tauri/rules/production.json` 固定正式地址和公开验签密钥。测试其他环境时可同时覆盖以下两个编译变量。

```powershell
$env:AICLEANER_RULES_BASE_URL = 'https://rules.example.com/v1/rules/windows/stable'
$env:AICLEANER_RULES_PUBLIC_KEY = '<keygen 输出的 64 位十六进制公钥>'
Set-Location src-tauri
cargo build --release --locked
cargo test --release --lib --locked
cargo test --release --lib --locked -- --ignored --nocapture
```

如需构建永远使用内置目录的版本，将 `AICLEANER_RULES_OFFLINE` 设为 `1`。忽略标记的测试中，规则发布与 npm 卸载使用临时目录，本机识别检查仅枚举现有安装。MSIX 卸载回归测试使用替身命令。

