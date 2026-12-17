import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const ROOT = path.resolve(__dirname, '..');

const BASELINE_PATH = path.join(ROOT, 'tauri-app', 'src-tauri', 'rules', 'baseline.json');
const OVERRIDES_PATH = path.join(ROOT, 'site', 'data', 'dossier-overrides.json');
const OUTPUT_DOSSIERS_PATH = path.join(ROOT, 'site', 'data', 'dossiers.json');
const OUTPUT_V2_MANIFEST_PATH = path.join(ROOT, 'site', 'data', 'v2-manifest.json');
const PROMPTS_DIR = path.join(ROOT, 'site', 'prompts');
const ASSETS_DIR = path.join(ROOT, 'site', 'assets');
const SKILL_SRC_PATH = path.join(ROOT, 'skills', 'ai-cleaner', 'SKILL.md');
const SKILL_SITE_DIR = path.join(ROOT, 'site', 'skill');
const ICONS_DIR = path.join(ROOT, 'tauri-app', 'src-tauri', 'icons');
const SITE_URL = 'https://down1982.github.io/ai-cleaner/';
const RULES_MANIFEST_URL = 'https://down1982.github.io/ai-cleaner-rules/v1/rules/windows/stable/manifest.json';
const V2_MANIFEST_URL = 'https://down1982.github.io/ai-cleaner-rules/v2/dossiers/manifest.json';
const V2_DOSSIERS_URL = 'https://down1982.github.io/ai-cleaner-rules/v2/dossiers/latest.json';
const SKILL_URL = `${SITE_URL}skill/SKILL.md`;

const PREFERRED_ORDER = [
  'orca',
  'codex',
  'claude',
  'antigravity',
  'cursor',
  'windsurf',
  'opencode',
  'gemini-cli',
  'openclaw',
  'chatgpt',
  'trae-cn',
  'qoder',
  'warp',
  'cc-switch',
  'doubao',
  'workbuddy',
  'workbuddy-ai',
  'zcode',
  't3-code',
  'cockpit-tools',
  'magpie-ai',
  'volit',
  'token-monitor',
];

function readJson(filePath) {
  return JSON.parse(fs.readFileSync(filePath, 'utf8'));
}

function ensureDir(dirPath) {
  fs.mkdirSync(dirPath, { recursive: true });
}

function dedupe(arr) {
  return [...new Set((arr || []).filter(Boolean))];
}

function mergeAppProfile(base, override = {}) {
  const macos = override.macos || {};
  const windows = override.windows || {};
  const bundleIds = dedupe([...(base.bundleIds || []), ...(macos.bundleIds || [])]);

  return {
    id: base.id,
    displayName: override.displayName || base.id,
    vendor: override.vendor || (base.win32?.[0]?.publisher ?? 'Unknown'),
    category: override.category || 'agent-desktop',
    riskLevel: override.riskLevel || 'medium',
    riskTag: override.riskTag || '标准生态应用',
    summary: override.summary || `${override.displayName || base.id} 本地安装与残留清理档案。`,
    npm: base.npm || [],
    msix: base.msix || [],
    win32: base.win32 || [],
    bundleIds,
    macos: {
      appPaths: macos.appPaths || [],
      bundleIds,
      processes: macos.processes || [],
      launchdPatterns: macos.launchdPatterns || [],
      sessionPaths: macos.sessionPaths || [],
      dataPaths: macos.dataPaths || [],
      cachePaths: macos.cachePaths || [],
      cliSymlinks: macos.cliSymlinks || [],
      injectedComponents: macos.injectedComponents || [],
      protectedPaths: macos.protectedPaths || [],
      verifyCommands: macos.verifyCommands || [],
    },
    windows: {
      installHints: windows.installHints || [],
      processes: windows.processes || [],
      servicePatterns: windows.servicePatterns || [],
      sessionPaths: windows.sessionPaths || [],
      dataPaths: windows.dataPaths || [],
      cachePaths: windows.cachePaths || [],
      envOverrides: windows.envOverrides || [],
      injectedComponents: windows.injectedComponents || [],
      protectedPaths: windows.protectedPaths || [],
      verifyCommands: windows.verifyCommands || [],
    },
  };
}

function formatList(items, fallback = '（无记录，按实际本机扫描补充）') {
  if (!items || items.length === 0) return `- ${fallback}`;
  return items.map((item) => `- \`${item}\``).join('\n');
}

function formatInjections(items) {
  if (!items || items.length === 0) {
    return '- 本应用暂无已知跨 Agent 注入条目；清理前仍建议只读搜索 `~/.agents/skills`、`~/.codex/hooks.json`、`~/.claude/settings.json`、`~/.gemini/config/hooks.json`。';
  }
  return items
    .map((item) => `- **${item.target}**（动作：\`${item.action}\`）：${item.note}`)
    .join('\n');
}

function buildAppPromptMarkdown(app) {
  const mac = app.macos;
  const win = app.windows;
  const promptUrl = `${SITE_URL}prompts/${app.id}.md`;

  return `# ${app.displayName}（\`${app.id}\`）卸载与抽丝剥茧归档档案

> 来源：AI Cleaner GitHub Pages（${SITE_URL}）  
> 厂商：${app.vendor} ｜ 风险等级：${app.riskLevel.toUpperCase()}（${app.riskTag}）  
> 直链档案：${promptUrl}

## 一、应用摘要

${app.summary}

## 二、macOS 生态档案

- **主程序路径**：${mac.appPaths.length ? mac.appPaths.map((x) => `\`${x}\``).join('、') : 'CLI / 无独立 .app'}
- **Bundle ID**：${mac.bundleIds.length ? mac.bundleIds.map((x) => `\`${x}\``).join('、') : '无'}
- **npm 包**：${app.npm.length ? app.npm.map((x) => `\`${x}\``).join('、') : '无'}
- **相关进程**：${mac.processes.length ? mac.processes.map((x) => `\`${x}\``).join('、') : '无'}
- **LaunchAgent / LaunchDaemon 模式**：${mac.launchdPatterns.length ? mac.launchdPatterns.map((x) => `\`${x}\``).join('、') : '无'}

### macOS 本地会话与记忆路径
${formatList(mac.sessionPaths)}

### macOS 应用数据与缓存路径
${formatList([...mac.dataPaths, ...mac.cachePaths])}

### macOS 跨 Agent 注入与外科手术修补点
${formatInjections(mac.injectedComponents)}

### macOS 防误删保护红线
${formatList(mac.protectedPaths, '用户工作区 Git 仓库、凭据与非目标代理脚本')}

## 三、Windows 生态档案

- **包/安装标识**：${win.installHints.length ? win.installHints.map((x) => `\`${x}\``).join('、') : '按 Add/Remove Programs 匹配'}
- **MSIX Family**：${app.msix.length ? app.msix.map((x) => `\`${x}\``).join('、') : '无'}
- **相关进程**：${win.processes.length ? win.processes.map((x) => `\`${x}\``).join('、') : '无'}
- **环境变量覆盖**：${win.envOverrides.length ? win.envOverrides.map((x) => `\`${x}\``).join('、') : '无'}

### Windows 本地会话与数据路径
${formatList([...win.sessionPaths, ...win.dataPaths, ...win.cachePaths])}

### Windows 跨 Agent 注入与修补点
${formatInjections(win.injectedComponents)}

### Windows 防误删保护红线
${formatList(win.protectedPaths, '用户源码仓库、凭据文件与共享技能目录')}

---

## 四、一键复制给本机 AI Agent 的完整卸载提示词

\`\`\`markdown
请作为本机系统清理与安全取证助手，对我本机的 **${app.displayName}**（id: \`${app.id}\`）执行“先盘点、先停止、先归档校验、再抽丝剥茧卸载、最后零残留核验”的安全卸载。无需下载外部 GUI，所有操作在本机完成，并严格遵守以下 6 条铁律：

1. **先做只读盘点与保护红线确认（不得提前删除任何文件）**：
   - 自动识别当前操作系统（macOS / Windows）。
   - macOS 重点检查：${mac.appPaths.concat(mac.dataPaths, mac.sessionPaths, mac.cachePaths).slice(0, 12).map((x) => `\`${x}\``).join('、') || '常见 Application Support / Caches / Preferences'}。
   - Windows 重点检查：${win.installHints.concat(win.sessionPaths, win.dataPaths).slice(0, 10).map((x) => `\`${x}\``).join('、') || 'AppData / LocalAppData / Programs / MSIX / npm'}。
   - **保护红线（严禁自动删除）**：${dedupe([...mac.protectedPaths, ...win.protectedPaths]).join('；') || '含 .git 的用户代码仓库/worktree、OAuth/API 凭据文件、多 Agent 共享目录及无关脚本'}。若命中上述目录，必须跳过删除并在最终报告明确列出。

2. **先停进程与后台驻留项（防止 SQLite WAL/SHM 损坏与自启复活）**：
   - macOS：检查 \`pgrep -fl\`、\`~/Library/LaunchAgents\`、\`/Library/LaunchAgents\`、\`/Library/LaunchDaemons\`；如有匹配项（${mac.processes.concat(mac.launchdPatterns).map((x) => `\`${x}\``).join('、') || app.displayName}），先使用 \`launchctl bootout\` / \`kill\` 安全停止并备份 plist。
   - Windows：停止进程（${win.processes.map((x) => `\`${x}\``).join('、') || app.displayName}）并检查计划任务/服务（${win.servicePatterns.map((x) => `\`${x}\``).join('、') || '按名称匹配'}）。

3. **先归档后删除（统一归档到 AI Cleaner 自有目录）**：
   - 无论原文件位于哪个目录，删除或修改任何文件前，先完整归档并保留原路径映射：
     - macOS 归档目录：\`~/Library/Application Support/AI Cleaner/Backups/${app.id}-<YYYYMMDD-HHMMSS>.zip\`
     - Windows 归档目录：\`%LOCALAPPDATA%\\AI Cleaner\\Backups\\${app.id}-<YYYYMMDD-HHMMSS>.zip\`
   - 归档包内包含 \`manifest.json\`（记录 \`schema: 2\`、\`originalPath\`、\`archiveRelativePath\`、\`sha256\`、\`size\`）及原始文件；打包后先运行校验（\`unzip -t\` 或 SHA-256 核对），**只有校验通过后才能执行后续删除**。
   - 若本机存在本地会话/历史库（如 ${mac.sessionPaths.slice(0, 5).map((x) => `\`${x}\``).join('、') || '会话目录'}），额外将纯会话副本导出到用户下载目录（\`~/Downloads/${app.displayName}-本地会话归档-<YYYYMMDD>.zip\` 或 Windows 下载目录）。

4. **卸载主程序、包管理器安装与 CLI 软链**：
   - macOS：备份并移除 \`.app\`（如 \`/Applications/${app.displayName}.app\`），解除全局 CLI 软链（${mac.cliSymlinks.length ? mac.cliSymlinks.map((x) => `\`${x}\``).join('、') : '检查 /usr/local/bin、/opt/homebrew/bin、~/.local/bin 指向目标 .app 的软链'}）；${app.npm.length ? `如通过 npm 全局安装，执行 \`npm uninstall -g ${app.npm.join(' ')}\`。` : '检查并清理相关 CLI 安装。'}
   - Windows：按安装包形态卸载（${app.msix.length ? `MSIX: \`${app.msix.join(', ')}\`; ` : ''}${app.npm.length ? `npm: \`${app.npm.join(', ')}\`; ` : ''}Win32 卸载程序或程序目录），清理失效快捷方式。

5. **外科手术式清理跨 Agent 注入组件（只移除目标条目，绝不删宿主配置）**：
${formatInjections(mac.injectedComponents.length ? mac.injectedComponents : win.injectedComponents)}
   - 修改任何 JSON/TOML 前必须已纳入步骤 3 的归档，并在修改后立即校验 JSON/TOML 语法有效。

6. **清理残留与软链并做零残留取证核验**：
   - 清理失效 \`Singleton*\` 软链、应用缓存/日志/Preferences（含 \`ByHost\`），移除清空后的应用父目录（禁止跟随符号链接删除外部目录）。
   - 执行零残留核验：
${(mac.verifyCommands.length ? mac.verifyCommands : [`pgrep -fl -i '${app.id}' || echo 'NO_PROCESS'`]).map((cmd) => `     - \`${cmd}\``).join('\n')}
   - 汇报清单：归档路径与完整性校验结果、会话导出包位置（如有）、已移除文件与注入条目数量、保留的受保护目录，以及零残留复检输出。
\`\`\`
`;
}

function buildUniversalPromptMarkdown() {
  return `# AI Cleaner 通用生态安全卸载提示词（任意本机应用）

> 统一跨平台云端档案：${V2_DOSSIERS_URL}  
> Pages 档案镜像：${SITE_URL}data/dossiers.json  
> 官方 Agent Skill：${SKILL_URL}  
> Agent 导航文件：${SITE_URL}llms.txt  
> Windows 签名规则清单：${RULES_MANIFEST_URL}

当你要卸载本机任意 AI 应用或桌面软件（即使尚未下载 AI Cleaner 客户端），可直接把以下提示词复制给你的 AI Coding Agent（Codex / Claude Code / Antigravity / Cursor 等）：

\`\`\`markdown
请帮我彻底、安全地卸载本机的 **<目标应用名>**（若知晓可补充 Bundle ID / npm 包名 / 安装路径：<可选项>），并按以下 AI Cleaner 安全规范执行，严禁直接粗暴 \`rm -rf\`：

1. **先联网核对最新档案（如本机无网可跳过并按本地实测扫描）**：
   - 优先读取 \`${V2_DOSSIERS_URL}\`（或备用 \`${SITE_URL}data/dossiers.json\`）中是否有该应用的最新生态档案（重点关注会话目录、后台守护进程、跨 Agent 注入 hooks/skills 与保护红线）。
2. **只读盘点与防误删红线**：
   - 自动识别当前 OS（macOS / Windows），盘点：主程序、后台进程与 LaunchAgent/LaunchDaemon/计划任务、Application Support / AppData 数据与缓存、CLI 软链/npm/MSIX、以及向 \`~/.agents/skills\`、\`~/.codex\`、\`~/.claude\`、\`~/.gemini\` 注入的配置。
   - **绝对红线**：遇到含 \`.git\` 的用户源码工作区、OAuth/API 凭据、多工具共享目录或无关用户脚本，一律跳过删除并在报告中明示。
3. **先停止进程与守护服务**：
   - 卸载与归档前，先停止目标进程并 \`bootout\` / 禁用自启项，防止 SQLite WAL/SHM 写入损坏或卸载后进程复活。
4. **先统一归档并校验，再执行删除**：
   - 不管原文件在系统何处，统一先归档压缩到 AI Cleaner 自有备份目录（macOS: \`~/Library/Application Support/AI Cleaner/Backups/\`，Windows: \`%LOCALAPPDATA%\\AI Cleaner\\Backups\\\`），包内写入记录 \`originalPath\` 与 \`sha256\` 的 \`manifest.json\`，通过 \`unzip -t\` / 校验后再删除原文件。
   - 如存在本地会话、记忆库或重要配置，另行导出纯会话备份包到用户 \`Downloads\` 目录。
5. **外科手术修补共享配置，清理软链与空壳目录**：
   - 宿主共享配置文件（如 \`hooks.json\`、\`config.toml\`、\`settings.json\`）只能用结构化解析剔除目标应用条目并验证语法有效，绝不整文件删除。
   - 不跟随软链删除目标外文件，清完子项后安全移除空的应用父目录。
6. **卸载后零残留核验**：
   - 复检进程、自启项、CLI 命令、全局包与遗留目录均清零，并输出完整执行报告（归档 ZIP 路径、校验结果、清理明细、受保护跳过项）。
\`\`\`
`;
}

function buildLlmsTxt(apps) {
  const lines = [
    '# AI Cleaner',
    '',
    '> 无需下载桌面端，即可获取 AI 应用生态档案、最新识别规则、可一键安装的 Agent Skill，以及安全卸载与归档回滚提示词。',
    '',
    `- 主页（可视化工作台与提示词生成器）: ${SITE_URL}`,
    `- 官方 Agent Skill (SKILL.md): ${SKILL_URL}`,
    `- 统一跨平台生态档案 v2 JSON (ai-cleaner-rules): ${V2_DOSSIERS_URL}`,
    `- 统一跨平台生态档案 v2 清单: ${V2_MANIFEST_URL}`,
    `- Pages 本地镜像档案 JSON: ${SITE_URL}data/dossiers.json`,
    `- 通用任意应用安全卸载提示词: ${SITE_URL}prompts/universal.md`,
    `- Windows 签名规则清单 v1 (ai-cleaner-rules): ${RULES_MANIFEST_URL}`,
    `- GitHub 仓库: https://github.com/down1982/ai-cleaner`,
    '',
    '## 已收录应用档案与直链提示词',
    '',
    ...apps.map(
      (app) =>
        `- ${app.displayName} (\`${app.id}\`, ${app.vendor}): ${SITE_URL}prompts/${app.id}.md | Web: ${SITE_URL}?app=${app.id}`,
    ),
    '',
  ];
  return lines.join('\n');
}

function main() {
  const baseline = readJson(BASELINE_PATH);
  const overrides = readJson(OVERRIDES_PATH);

  const mergedMap = new Map();
  for (const baseProfile of baseline.profiles || []) {
    const override = overrides.profiles?.[baseProfile.id] || {};
    mergedMap.set(baseProfile.id, mergeAppProfile(baseProfile, override));
  }

  for (const [id, override] of Object.entries(overrides.profiles || {})) {
    if (!mergedMap.has(id)) {
      mergedMap.set(id, mergeAppProfile({ id }, override));
    }
  }

  const orderedApps = [];
  for (const id of PREFERRED_ORDER) {
    if (mergedMap.has(id)) {
      orderedApps.push(mergedMap.get(id));
      mergedMap.delete(id);
    }
  }
  for (const remaining of mergedMap.values()) {
    orderedApps.push(remaining);
  }

  ensureDir(path.dirname(OUTPUT_DOSSIERS_PATH));
  ensureDir(PROMPTS_DIR);
  ensureDir(ASSETS_DIR);
  ensureDir(SKILL_SITE_DIR);

  const generatedAt = new Date().toISOString();
  const outputDossiers = {
    schema: 2,
    generatedAt,
    siteUrl: SITE_URL,
    skillUrl: SKILL_URL,
    v2ManifestUrl: V2_MANIFEST_URL,
    v2DossiersUrl: V2_DOSSIERS_URL,
    liveRulesManifestUrl: RULES_MANIFEST_URL,
    backupDirs: {
      macos: '~/Library/Application Support/AI Cleaner/Backups/',
      windows: '%LOCALAPPDATA%\\AI Cleaner\\Backups\\',
    },
    apps: orderedApps,
  };

  const dossiersText = JSON.stringify(outputDossiers, null, 2) + '\n';
  fs.writeFileSync(OUTPUT_DOSSIERS_PATH, dossiersText, 'utf8');

  const sha256 = crypto.createHash('sha256').update(dossiersText, 'utf8').digest('hex');
  const bytes = Buffer.byteLength(dossiersText, 'utf8');
  const v2Manifest = {
    schema: 2,
    revision: 2,
    generatedAt,
    sha256,
    bytes,
    appCount: orderedApps.length,
    latestPath: 'latest.json',
  };
  fs.writeFileSync(OUTPUT_V2_MANIFEST_PATH, JSON.stringify(v2Manifest, null, 2) + '\n', 'utf8');

  for (const app of orderedApps) {
    const md = buildAppPromptMarkdown(app);
    fs.writeFileSync(path.join(PROMPTS_DIR, `${app.id}.md`), md, 'utf8');
  }
  fs.writeFileSync(path.join(PROMPTS_DIR, 'universal.md'), buildUniversalPromptMarkdown(), 'utf8');
  fs.writeFileSync(path.join(ROOT, 'site', 'llms.txt'), buildLlmsTxt(orderedApps), 'utf8');
  fs.writeFileSync(path.join(ROOT, 'site', '.nojekyll'), '', 'utf8');

  if (fs.existsSync(SKILL_SRC_PATH)) {
    fs.copyFileSync(SKILL_SRC_PATH, path.join(SKILL_SITE_DIR, 'SKILL.md'));
  }

  for (const fileName of ['clasp.svg', 'icon.png']) {
    const src = path.join(ICONS_DIR, fileName);
    if (fs.existsSync(src)) {
      fs.copyFileSync(src, path.join(ASSETS_DIR, fileName));
    }
  }

  console.log(`Generated ${orderedApps.length} app dossiers (schema 2, sha256=${sha256.slice(0, 12)}...), prompts, v2-manifest.json, and skill/SKILL.md into site/.`);
}

main();
