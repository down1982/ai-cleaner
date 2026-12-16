const DOSSIERS_URL = './data/dossiers.json';
const V2_DOSSIERS_URL = 'https://down1982.github.io/ai-cleaner-rules/v2/dossiers/latest.json';
const LIVE_MANIFEST_URL = 'https://down1982.github.io/ai-cleaner-rules/v1/rules/windows/stable/manifest.json';
const LIVE_REVISIONS_BASE = 'https://down1982.github.io/ai-cleaner-rules/v1/rules/windows/stable/revisions/';
const SITE_BASE = 'https://down1982.github.io/ai-cleaner/';
const ISSUE_BASE = 'https://github.com/down1982/ai-cleaner/issues/new';

const MODE_CTA_LABELS = {
  full: '一键复制完整卸载提示词',
  audit: '一键复制只读体检提示词',
  backup: '一键复制会话导出提示词',
  restore: '一键复制安全恢复提示词',
};

const state = {
  apps: [],
  generatedAt: '',
  v2Synced: false,
  v2AppCount: 0,
  liveRevision: null,
  selectedId: 'orca',
  isCustom: false,
  os: detectDefaultOs(),
  mode: 'full',
  lastDossierMode: null,
  filter: 'all',
  search: '',
  expandedPrompt: false,
  options: {
    archiveOwn: true,
    exportDownloads: true,
    surgicalPatch: true,
    protectGit: true,
  },
  custom: {
    name: '自定义目标应用',
    ident: '',
    paths: '',
  },
};

const els = {
  syncPill: document.getElementById('sync-status'),
  syncText: document.getElementById('sync-status-text'),
  btnCopySkill: document.getElementById('btn-copy-skill'),
  searchInput: document.getElementById('search-input'),
  filterButtons: [...document.querySelectorAll('.filter-pill')],
  btnCustomMode: document.getElementById('btn-custom-mode'),
  appList: document.getElementById('app-list'),
  detailName: document.getElementById('detail-name'),
  detailVendor: document.getElementById('detail-vendor'),
  detailRisk: document.getElementById('detail-risk'),
  detailSummary: document.getElementById('detail-summary'),
  detailMdLink: document.getElementById('detail-md-link'),
  btnCopyLink: document.getElementById('btn-copy-link'),
  customForm: document.getElementById('custom-form'),
  customName: document.getElementById('custom-name'),
  customIdent: document.getElementById('custom-ident'),
  customPaths: document.getElementById('custom-paths'),
  osButtons: [...document.querySelectorAll('[data-os]')],
  modeButtons: [...document.querySelectorAll('[data-mode]')],
  togglesRow: document.getElementById('toggles-row'),
  toggleLabels: [...document.querySelectorAll('.toggle-item[data-modes]')],
  optArchiveOwn: document.getElementById('opt-archive-own'),
  optExportDownloads: document.getElementById('opt-export-downloads'),
  optSurgicalPatch: document.getElementById('opt-surgical-patch'),
  optProtectGit: document.getElementById('opt-protect-git'),
  btnCopyPrompt: document.getElementById('btn-copy-prompt'),
  btnCopyAgentUrl: document.getElementById('btn-copy-agent-url'),
  btnDownloadMd: document.getElementById('btn-download-md'),
  btnToggleExpand: document.getElementById('btn-toggle-expand'),
  promptMeta: document.getElementById('prompt-meta'),
  promptPreview: document.getElementById('prompt-preview'),
  restoreCard: document.getElementById('restore-card'),
  restorePaths: document.getElementById('restore-paths'),
  restoreCmd: document.getElementById('restore-cmd'),
  btnCopyRestoreCmd: document.getElementById('btn-copy-restore-cmd'),
  onelinerCard: document.getElementById('oneliner-card'),
  onelinerDetails: document.getElementById('oneliner-details'),
  cardOneliner: document.getElementById('card-oneliner'),
  btnCopyOneliner: document.getElementById('btn-copy-oneliner'),
  dossierDetails: document.getElementById('dossier-details'),
  dossierHeading: document.getElementById('dossier-heading'),
  dossierSub: document.getElementById('dossier-sub'),
  cardIdent: document.getElementById('card-ident'),
  cardProcess: document.getElementById('card-process'),
  cardSessions: document.getElementById('card-sessions'),
  cardInjected: document.getElementById('card-injected'),
  cardData: document.getElementById('card-data'),
  cardProtected: document.getElementById('card-protected'),
  verifyCard: document.getElementById('verify-card'),
  cardVerify: document.getElementById('card-verify'),
  btnCopyVerify: document.getElementById('btn-copy-verify'),
  footerPromptLink: document.getElementById('footer-prompt-link'),
  footerBuildInfo: document.getElementById('footer-build-info'),
  toast: document.getElementById('toast'),
};

function detectDefaultOs() {
  const ua = (navigator.userAgent || '').toLowerCase();
  if (ua.includes('windows')) return 'windows';
  return 'macos';
}

function showToast(message) {
  els.toast.textContent = message;
  els.toast.hidden = false;
  clearTimeout(showToast._timer);
  showToast._timer = setTimeout(() => {
    els.toast.hidden = true;
  }, 2400);
}

async function copyText(text, successMsg) {
  try {
    if (navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(text);
    } else {
      throw new Error('clipboard unavailable');
    }
  } catch {
    const area = document.createElement('textarea');
    area.value = text;
    area.setAttribute('readonly', '');
    area.style.position = 'fixed';
    area.style.left = '-9999px';
    document.body.appendChild(area);
    area.select();
    document.execCommand('copy');
    document.body.removeChild(area);
  }
  showToast(successMsg);
}

function escapeHtml(str) {
  return String(str)
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;');
}

function buildIssueUrl(prefillName = '') {
  const title = prefillName
    ? `[Dossier] 新增或补充 ${prefillName} 生态档案`
    : '[Dossier] 新增或补充 AI 应用生态档案';
  const body = [
    `应用名称：${prefillName || ''}`,
    `目标系统：macOS / Windows`,
    `Bundle ID / npm 包 / Win32 名称：`,
    `本地会话与数据路径：`,
    `跨 Agent 注入与需保护路径：`,
  ].join('\n');
  const url = new URL(ISSUE_BASE);
  url.searchParams.set('title', title);
  url.searchParams.set('body', body);
  return url.toString();
}

function skillInstallCommand() {
  if (state.os === 'windows') {
    return `New-Item -ItemType Directory -Force "$env:USERPROFILE\\.agents\\skills\\ai-cleaner" | Out-Null; Invoke-WebRequest -Uri "${SITE_BASE}skill/SKILL.md" -OutFile "$env:USERPROFILE\\.agents\\skills\\ai-cleaner\\SKILL.md"`;
  }
  return `mkdir -p ~/.agents/skills/ai-cleaner && curl -fsSL ${SITE_BASE}skill/SKILL.md -o ~/.agents/skills/ai-cleaner/SKILL.md`;
}

function buildDynamicFallbackApp(profile) {
  const winNames = (profile.win32 || []).map((w) => `${w.name} (${w.publisher})`);
  return {
    id: profile.id,
    displayName: profile.win32?.[0]?.name || profile.id,
    vendor: profile.win32?.[0]?.publisher || '社区规则',
    category: profile.npm?.length ? 'cli' : 'agent-desktop',
    riskLevel: 'medium',
    riskTag: '云端 rules 同步',
    summary: `由云端 ai-cleaner-rules 实时同步的识别规则（${profile.id}）。`,
    npm: profile.npm || [],
    msix: profile.msix || [],
    win32: profile.win32 || [],
    bundleIds: profile.bundleIds || [],
    macos: {
      appPaths: [`/Applications/${profile.id}.app`],
      bundleIds: profile.bundleIds || [],
      processes: [profile.id],
      launchdPatterns: [`*${profile.id}*`],
      sessionPaths: [],
      dataPaths: [`~/Library/Application Support/${profile.id}`, `~/.${profile.id}`],
      cachePaths: [`~/Library/Caches/*${profile.id}*`],
      cliSymlinks: (profile.npm || []).map((pkg) => `npm uninstall -g ${pkg}`),
      injectedComponents: [],
      protectedPaths: ['含 .git 的用户代码仓库与凭据文件'],
      verifyCommands: [`pgrep -fl -i '${profile.id}' || echo 'NO_PROCESS'`],
    },
    windows: {
      installHints: [
        ...(profile.msix || []).map((m) => `MSIX: ${m}`),
        ...(profile.npm || []).map((n) => `npm: ${n}`),
        ...winNames.map((w) => `Win32: ${w}`),
      ],
      processes: [`${profile.id}.exe`],
      servicePatterns: [`*${profile.id}*`],
      sessionPaths: [],
      dataPaths: [`%APPDATA%\\${profile.id}`, `%LOCALAPPDATA%\\${profile.id}`],
      cachePaths: [],
      envOverrides: [],
      injectedComponents: [],
      protectedPaths: ['用户源码仓库与凭据文件'],
      verifyCommands: [`Get-Process '*${profile.id}*' -ErrorAction SilentlyContinue`],
    },
  };
}

function buildActiveApp() {
  if (state.isCustom) {
    const rawName = (state.custom.name || '').trim() || '自定义目标应用';
    const rawIdent = (state.custom.ident || '').trim();
    const rawPaths = (state.custom.paths || '')
      .split(/[,，;\n]+/)
      .map((s) => s.trim())
      .filter(Boolean);
    const slug =
      rawName
        .toLowerCase()
        .replace(/[^a-z0-9_-]+/g, '-')
        .replace(/^-+|-+$/g, '') || 'custom-app';

    return {
      id: slug,
      displayName: rawName,
      vendor: '自定义应用',
      category: 'custom',
      riskLevel: 'medium',
      riskTag: '自定义扫描模式',
      summary: `针对本机「${rawName}」的抽丝剥茧卸载方案：先定位主程序、守护进程与跨 Agent 注入，再统一归档校验与清理。`,
      npm: rawIdent && !rawIdent.includes('.') ? [rawIdent] : [],
      msix: [],
      win32: [],
      bundleIds: rawIdent && rawIdent.includes('.') ? [rawIdent] : [],
      macos: {
        appPaths: [`/Applications/${rawName}.app`],
        bundleIds: rawIdent && rawIdent.includes('.') ? [rawIdent] : [],
        processes: [rawName, slug],
        launchdPatterns: [`*${slug}*`],
        sessionPaths: rawPaths,
        dataPaths: [
          `~/Library/Application Support/${rawName}`,
          `~/.${slug}`,
          ...rawPaths,
        ],
        cachePaths: [
          `~/Library/Caches/*${slug}*`,
          `~/Library/Logs/${rawName}`,
        ],
        cliSymlinks: [`检查 /usr/local/bin、/opt/homebrew/bin、~/.local/bin 中与 ${rawName} 相关的命令/软链`],
        injectedComponents: [
          {
            target: '~/.agents/skills、~/.codex/hooks.json、~/.claude/settings.json、~/.gemini/config/hooks.json',
            action: 'search_then_surgical_patch',
            note: `先只读检索是否包含 ${rawName} / ${slug} 注入条目；若有，先归档再做结构化剔除`,
          },
        ],
        protectedPaths: [
          '包含 .git 的用户代码仓库或 worktree（严禁自动删除）',
          '独立代理脚本及非目标应用的共享配置目录',
        ],
        verifyCommands: [
          `pgrep -fl -i '${rawName}' || echo 'NO_TARGET_PROCESS'`,
          `ls -la ~/Library/LaunchAgents /Library/LaunchAgents /Library/LaunchDaemons 2>/dev/null | grep -i '${slug}' || echo 'NO_LAUNCHD'`,
        ],
      },
      windows: {
        installHints: [rawIdent || `Win32 / MSIX / npm 搜索 ${rawName}`],
        processes: [`${rawName}.exe`],
        servicePatterns: [`*${rawName}*`],
        sessionPaths: rawPaths,
        dataPaths: [`%APPDATA%\\${rawName}`, `%LOCALAPPDATA%\\${rawName}`, ...rawPaths],
        cachePaths: [`%LOCALAPPDATA%\\${rawName}\\Cache`],
        envOverrides: [],
        injectedComponents: [
          {
            target: '%USERPROFILE%\\.agents\\skills、.codex\\hooks.json、.claude\\settings.json',
            action: 'search_then_surgical_patch',
            note: '仅移除明确属于目标应用的注入项',
          },
        ],
        protectedPaths: ['用户代码仓库、凭据与共享 Agent 配置'],
        verifyCommands: [
          `Get-Process '*${rawName}*' -ErrorAction SilentlyContinue`,
          `Get-ScheduledTask | Where-Object { $_.TaskName -match '${rawName}' }`,
        ],
      },
    };
  }
  return state.apps.find((a) => a.id === state.selectedId) || state.apps[0];
}

function getFilteredApps() {
  const q = state.search.trim().toLowerCase();
  return state.apps.filter((app) => {
    if (state.filter === 'high' && app.riskLevel !== 'high') return false;
    if (state.filter === 'desktop-ide' && app.category !== 'agent-desktop' && app.category !== 'ide') return false;
    if (state.filter === 'cli-utility' && app.category !== 'cli' && app.category !== 'utility') return false;

    if (!q) return true;
    const haystack = [
      app.id,
      app.displayName,
      app.vendor,
      app.summary,
      ...(app.bundleIds || []),
      ...(app.npm || []),
      ...(app.msix || []),
      ...(app.win32 || []).map((w) => `${w.name} ${w.publisher}`),
    ]
      .join(' ')
      .toLowerCase();
    return haystack.includes(q);
  });
}

function buildOneLinerAudit(app) {
  const token = app.id.replace(/[^a-zA-Z0-9._-]/g, '') || 'app';
  const namePattern = token === 'orca' ? 'orca|stablyai' : token;
  if (state.os === 'windows') {
    return `powershell -NoProfile -Command "` +
      `Write-Host '=== Processes ==='; Get-Process *${token}* -ErrorAction SilentlyContinue | Select-Object ProcessName,Id,Path; ` +
      `Write-Host '=== Tasks ==='; Get-ScheduledTask | Where-Object {$_.TaskName -match '${token}'} | Select-Object TaskName,State; ` +
      `Write-Host '=== Data Paths ==='; @(\\"$env:APPDATA\\${token}\\",\\"$env:LOCALAPPDATA\\${token}\\",\\"$env:USERPROFILE\\.${token}\\") | ForEach-Object { if (Test-Path $_) { $_ } }; ` +
      `Write-Host '=== Cross-Agent Refs ==='; Get-ChildItem -Path \\"$env:USERPROFILE\\.codex\\",\\"$env:USERPROFILE\\.claude\\",\\"$env:USERPROFILE\\.gemini\\" -Recurse -ErrorAction SilentlyContinue -Include *.json,*.toml,*.md | Select-String -Pattern '${namePattern}' -SimpleMatch:$false | Select-Object -First 20 Path,LineNumber"`;
  }

  const macDataDirs = [...new Set([...(app.macos?.appPaths || []), ...(app.macos?.dataPaths || []), ...(app.macos?.sessionPaths || [])])]
    .map((p) => p.replace(/\*.*$/, '').replace(/^~\//, '$HOME/'))
    .slice(0, 6);
  const pathsArg = macDataDirs.map((p) => `"${p}"`).join(' ');

  return `zsh -c 'echo "=== Processes ==="; pgrep -fl -i "${namePattern}" || true; ` +
    `echo "=== Launchd ==="; ls -la ~/Library/LaunchAgents /Library/LaunchAgents /Library/LaunchDaemons 2>/dev/null | grep -iE "${namePattern}" || true; ` +
    `echo "=== Disk Usage ==="; for p in ${pathsArg}; do [ -e "$p" ] && du -sh "$p"; done; ` +
    `echo "=== Cross-Agent Refs ==="; grep -rn -iE "${namePattern}" ~/.codex/hooks.json ~/.codex/config.toml ~/.claude/settings.json ~/.gemini/config/hooks.json ~/.agents/skills 2>/dev/null | head -n 30 || true'`;
}

function buildRestoreQuickCommand(app) {
  if (state.os === 'windows') {
    return `Get-ChildItem "$env:LOCALAPPDATA\\AI Cleaner\\Backups\\*${app.id}*.zip" | Sort-Object LastWriteTime -Descending`;
  }
  return `"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" list-backups\n` +
    `"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" restore ~/Library/Application\\ Support/AI\\ Cleaner/Backups/${app.displayName}-*.zip --only hooks.json`;
}

function generatePrompt(app) {
  const osName = state.os === 'macos' ? 'macOS' : 'Windows';
  const osData = state.os === 'macos' ? app.macos : app.windows;
  const backupRoot =
    state.os === 'macos'
      ? '~/Library/Application Support/AI Cleaner/Backups/'
      : '%LOCALAPPDATA%\\AI Cleaner\\Backups\\';
  const restoreRoot =
    state.os === 'macos'
      ? '~/Library/Application Support/AI Cleaner/Restored/'
      : '%LOCALAPPDATA%\\AI Cleaner\\Restored\\';
  const downloadsExport =
    state.os === 'macos'
      ? `~/Downloads/${app.displayName}-本地会话归档-<YYYYMMDD>.zip`
      : `%USERPROFILE%\\Downloads\\${app.displayName}-本地会话归档-<YYYYMMDD>.zip`;

  const identSummary =
    state.os === 'macos'
      ? [
          ...(osData.appPaths || []),
          ...(osData.bundleIds || []).map((b) => `BundleID: ${b}`),
          ...(app.npm || []).map((n) => `npm: ${n}`),
        ]
      : [
          ...(osData.installHints || []),
          ...(app.msix || []).map((m) => `MSIX: ${m}`),
          ...(app.npm || []).map((n) => `npm: ${n}`),
        ];

  const dataAndSessions = [
    ...(osData.sessionPaths || []),
    ...(osData.dataPaths || []),
    ...(osData.cachePaths || []),
  ];
  const uniquePaths = [...new Set(dataAndSessions)];

  const injectionLines = (osData.injectedComponents || []).length
    ? osData.injectedComponents.map(
        (inj, i) => `   ${i + 1}. \`${inj.target}\`（\`${inj.action}\`）：${inj.note}`,
      )
    : ['   - 只读检索 `~/.agents/skills`、`~/.codex/hooks.json`、`~/.claude/settings.json`、`~/.gemini/config/hooks.json` 是否存在目标应用写入的条目。'];

  const protectedLines = (osData.protectedPaths || []).length
    ? osData.protectedPaths
    : ['包含 `.git` 的用户代码仓库/worktree、OAuth/API 凭据与无关第三方脚本'];

  const verifyLines = (osData.verifyCommands || []).length
    ? osData.verifyCommands
    : [`pgrep -fl -i '${app.id}'`];

  if (state.mode === 'audit') {
    return [
      `请作为本机只读取证与诊断助手，对我当前 **${osName}** 上的 **${app.displayName}**（id: \`${app.id}\`）执行一次完整的生态残留盘点。`,
      `**严格只读约束**：本次仅扫描与统计，不得删除、移动或修改任何文件、注册表、配置或进程。`,
      '',
      `1. **联网参考最新档案（可选）**：如允许访问网络，可核对 \`${V2_DOSSIERS_URL}\`（或 \`${SITE_BASE}data/dossiers.json\`）中 \`${app.id}\` 的条目作为对照；离线时直接按本机实测排查。`,
      `2. **核查应用与安装来源**：`,
      `   - 预期标识：${identSummary.length ? identSummary.map((x) => `\`${x}\``).join('、') : app.displayName}`,
      `3. **核查运行中进程与后台驻留项**：`,
      `   - 进程关键字：${(osData.processes || [app.displayName]).map((x) => `\`${x}\``).join('、')}`,
      `   - 后台项（LaunchAgent/Daemon 或 计划任务/服务）：${(state.os === 'macos' ? osData.launchdPatterns : osData.servicePatterns)?.join('、') || app.id}`,
      `4. **盘点本地会话、数据、缓存与隐藏软链**：`,
      `   - 重点目录：${uniquePaths.length ? uniquePaths.map((x) => `\`${x}\``).join('、') : '标准应用数据与缓存目录'}`,
      `   - 统计每个命中路径的文件数、磁盘占用及最近修改时间；识别指向外部的符号链接（禁止穿透扫描外部项目）。`,
      `5. **检测跨 Agent 注入与保护红线**：`,
      ...injectionLines,
      `   - **高危防误删核查**：${protectedLines.map((x) => `\`${x}\``).join('；')}`,
      `6. **输出格式**：按「主程序/包安装」「后台守护项」「本地会话与记忆」「跨 Agent 注入」「缓存与偏好」「受保护跳过项」六张清单汇总，最后给出建议归档体积预估。`,
    ].join('\n');
  }

  if (state.mode === 'backup') {
    return [
      `请对我当前 **${osName}** 上的 **${app.displayName}**（id: \`${app.id}\`）执行**仅归档本地会话与关键配置**操作，**严禁删除任何原始文件或卸载应用**。`,
      '',
      `1. **一致性保护**：`,
      `   - 检查是否有正在写入 SQLite（WAL/SHM）的进程（${(osData.processes || [app.displayName]).map((x) => `\`${x}\``).join('、')}）；如发现 DB 处于活跃写入，先提示并安全暂停或使用 SQLite online backup / 一致性快照拷贝，确保会话数据库不损坏。`,
      `2. **纳入导出范围的路径**：`,
      `   - 本地会话与记忆目录：${(osData.sessionPaths || []).length ? osData.sessionPaths.map((x) => `\`${x}\``).join('、') : '本应用存储聊天记录、数据库与记忆的目录'}`,
      `   - 关键配置（排除大体积缓存 Cache/GPUCache/logs）。`,
      `3. **统一归档与校验目标**：`,
      state.options.archiveOwn
        ? `   - AI Cleaner 统一备份目录：\`${backupRoot}${app.id}-sessions-<YYYYMMDD-HHMMSS>.zip\`，随包写入 \`manifest.json\`（含每项 \`originalPath\` 与 \`sha256\`）。`
        : '   - 按要求保留标准归档清单与 SHA-256 校验码。',
      state.options.exportDownloads
        ? `   - 同时导出纯会话可读/可迁移压缩包至下载目录：\`${downloadsExport}\`。`
        : '   - 不额外输出到下载目录。',
      `4. **安全校验**：打包完成后运行完整性测试（\`unzip -t\` 或 SHA-256 校验），输出文件总数、压缩包大小与逐项文件路径映射。`,
    ].join('\n');
  }

  if (state.mode === 'restore') {
    return [
      `请帮我从 AI Cleaner 统一归档目录中，安全校验并恢复 **${app.displayName}**（id: \`${app.id}\`，系统：${osName}）的指定备份内容。请严格遵守“先全包 SHA-256 验真、默认非破坏提取、原位写回必留 .pre-restore 防覆盖备份”原则：`,
      '',
      `1. **列出并锁定目标归档包**：`,
      state.os === 'macos'
        ? `   - 若本机已安装 CLI，直接运行：\`"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" list-backups\`；否则列出 \`${backupRoot}\` 下匹配 \`${app.displayName}\` / \`${app.id}\` 的 ZIP。`
        : `   - 列出 \`${backupRoot}\` 中匹配 \`${app.displayName}\` / \`${app.id}\` 的归档 ZIP（按时间倒序）。`,
      `2. **逐文件 SHA-256 完整性验真（未通过前禁止写出任何文件）**：`,
      state.os === 'macos'
        ? `   - 若已装 CLI，执行 \`"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" verify "<归档.zip>"\`；或解析包内 \`manifest.json\` 对全部条目逐一验证 \`sha256\` 与文件大小。`
        : `   - 解析包内 \`manifest.json\`（或使用桌面端「备份与恢复」页）核验全部条目 \`sha256\` 与字节长度。`,
      `3. **按需选择恢复模式**：`,
      `   - **模式 A（推荐 · 安全独立恢复，绝不覆盖现有文件）**：将全部或局部文件（例如只恢复 \`hooks.json\` 或 \`sessions\`）解压至 \`${restoreRoot}\` 下的新目录：\n     - CLI 示例（macOS）：\`"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" restore "<归档.zip>"\`（可追加 \`--only hooks.json\` 精确筛选）。`,
      `   - **模式 B（原位回滚，仅当用户明确要求写回原路径时执行）**：基于 \`manifest.json\`（\`schema: 2\`）记录的 \`originalPath\` 写回原位；若原位已有文件，**必须先重命名为 \`<原文件名>.pre-restore.<YYYYMMDD-HHMMSS>\` 防覆盖备份**，且校验祖先目录不含符号链接越权：\n     - CLI 示例（macOS）：\`"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" restore "<归档.zip>" --only hooks.json --in-place --confirm\``,
      `4. **恢复报告**：输出已验真文件数、实际恢复文件数与路径、以及产生的 \`.pre-restore\` 备份文件列表。`,
    ].join('\n');
  }

  // Full mode
  const lines = [
    `请作为本机系统清理与安全取证助手，对我当前 **${osName}** 上的 **${app.displayName}**（id: \`${app.id}\`）执行“先盘点、先停进程、先归档校验、再抽丝剥茧卸载、最后零残留核验”的完整卸载。请按以下顺序逐步执行并汇报结果：`,
    '',
    `### 1. 只读盘点与保护红线确认（不得提前删除任何文件）`,
    `- **参考档案**：（如可联网，可对照 \`${V2_DOSSIERS_URL}\` 或 \`${SITE_BASE}prompts/${app.id}.md\`）`,
    `- **安装与包标识**：${identSummary.length ? identSummary.map((x) => `\`${x}\``).join('、') : app.displayName}`,
    `- **重点排查目录**：${uniquePaths.length ? uniquePaths.map((x) => `\`${x}\``).join('、') : '主程序、Application Support/AppData、Caches、Preferences'}`,
  ];

  if (state.options.protectGit) {
    lines.push(
      `- **防误删保护红线（命中必须跳过并在报告明示）**：${protectedLines.join('；')}。如目录内包含 \`.git\`（Git 工作区/worktree）或用户个人代理脚本/凭据文件，**严禁删除**！`,
    );
  }

  lines.push(
    '',
    `### 2. 先停止目标进程与后台驻留项（防止数据库损坏与进程复活）`,
    state.os === 'macos'
      ? `- 检查并停止运行进程（${(osData.processes || [app.displayName]).map((x) => `\`${x}\``).join('、')}），同时检查 \`~/Library/LaunchAgents\`、\`/Library/LaunchAgents\`、\`/Library/LaunchDaemons\` 中匹配 \`${(osData.launchdPatterns || [app.id]).join(' / ')}\` 的驻留配置，先 \`launchctl bootout\` 卸载服务。`
      : `- 停止相关进程（${(osData.processes || [app.displayName]).map((x) => `\`${x}\``).join('、')}），并排查计划任务与 Windows 服务（${(osData.servicePatterns || [app.id]).join(' / ')}）。`,
    '',
    `### 3. 先统一归档并完整性校验，未校验通过前禁止删除`,
    state.options.archiveOwn
      ? `- 不管原文件位于系统何处（包括 \`.app\` 配置、\`~/.orca\` 等根目录 dotfiles、LaunchAgents、CLI 软链目标或即将修改的宿主配置文件原文），全部保留原始目录映射统一归档至 AI Cleaner 自有目录：\n  - \`${backupRoot}${app.id}-<YYYYMMDD-HHMMSS>.zip\`\n  - 包内写入记录每项 \`originalPath\` 与 \`sha256\` 的 \`manifest.json\`，并通过 \`unzip -t\` / SHA-256 校验。`
      : `- 删除或修改前先做本地备份并验证 ZIP 完整性。`,
    state.options.exportDownloads
      ? `- 如本机存在本地会话、SQLite 历史库或 Bot 记忆，额外导出不含重缓存的纯会话压缩包至：\`${downloadsExport}\`。`
      : `- 本次按用户选项不额外向下载目录输出会话包（统一保留在上方备份归档目录中）。`,
    '',
    `### 4. 卸载主程序、包管理器与 CLI 软链`,
    state.os === 'macos'
      ? `- 确认归档校验通过后移除主程序（${(osData.appPaths || [`/Applications/${app.displayName}.app`]).map((x) => `\`${x}\``).join('、')}）；${app.npm?.length ? `若检测到 npm 全局包，执行 \`npm uninstall -g ${app.npm.join(' ')}\`；` : ''}解除残留全局 CLI 软链（${(osData.cliSymlinks || []).length ? osData.cliSymlinks.join('、') : '/usr/local/bin、/opt/homebrew/bin、~/.local/bin'}）。`
      : `- 确认归档校验通过后执行主程序卸载（${identSummary.join('、') || app.displayName}），清理开始菜单/桌面失效快捷方式。`,
    '',
    `### 5. ${state.options.surgicalPatch ? '外科手术式清理跨 Agent 注入组件' : '检查跨 Agent 注入项（仅做标注，按需确认后再改）'}`,
    ...injectionLines,
    state.options.surgicalPatch
      ? `- **严格要求**：对于 \`hooks.json\`、\`settings.json\`、\`config.toml\` 等共享文件，必须先纳入第 3 步归档，再用结构化 JSON/TOML 解析**仅剔除属于 ${app.displayName} 的条目**，修改后立刻校验文件语法有效，严禁整文件删除！`
      : `- 本次仅识别与备份注入配置，若确实发现污染项请在执行前向我确认。`,
    '',
    `### 6. 清理残留文件、软链与空壳目录，并执行零残留核验`,
    `- 清理剩余缓存、\`HTTPStorages\`、\`Preferences\`（含 \`ByHost\`）、失效 \`Singleton*\` 软链及清空后的空父目录（**禁止跟随符号链接删除外部目录**）。`,
    `- 执行以下命令复检并把真实输出附在最终报告中：`,
    ...verifyLines.map((cmd) => `  - \`${cmd}\``),
    `- 最终向我汇报：归档包路径与校验状态、会话导出位置、已删除项统计、被保护而跳过的目录、以及零残留复检结果。`,
  );

  return lines.join('\n');
}

function renderAppList() {
  const filtered = getFilteredApps();
  els.btnCustomMode.classList.toggle('active', state.isCustom);

  if (!filtered.length) {
    const issueHref = escapeHtml(buildIssueUrl(state.search.trim()));
    els.appList.innerHTML = `<div class="empty-list">未找到「${escapeHtml(state.search)}」。<br><a href="${issueHref}" target="_blank" rel="noopener">投稿新档案 ↗</a> 或点击「+ 自定义应用」</div>`;
    return;
  }

  els.appList.innerHTML = filtered
    .map((app) => {
      const active = !state.isCustom && app.id === state.selectedId;
      const highBadge = app.riskLevel === 'high' ? '<span class="badge-high">高侵入</span>' : '';
      return `
        <button type="button" class="app-item ${active ? 'active' : ''}" data-app-id="${escapeHtml(app.id)}" role="option" aria-selected="${active}">
          <div class="app-item-top">
            <span class="app-item-name">${escapeHtml(app.displayName)}</span>
            ${highBadge}
          </div>
          <span class="app-item-vendor">${escapeHtml(app.vendor)}</span>
        </button>
      `;
    })
    .join('');

  els.appList.querySelectorAll('.app-item').forEach((btn) => {
    btn.addEventListener('click', () => {
      state.isCustom = false;
      state.selectedId = btn.dataset.appId;
      syncUrl();
      renderAll();
    });
  });
}

function fillList(el, items, emptyText) {
  if (!items || !items.length) {
    el.innerHTML = `<li class="empty-note">${escapeHtml(emptyText)}</li>`;
    return;
  }
  el.innerHTML = items.map((item) => `<li><code>${escapeHtml(item)}</code></li>`).join('');
}

function renderDossierCards(app) {
  const isMac = state.os === 'macos';
  const osData = isMac ? app.macos : app.windows;
  els.dossierHeading.textContent = `查看 ${app.displayName} · ${isMac ? 'macOS' : 'Windows'} 生态档案明细`;

  const identItems = isMac
    ? [
        ...(osData.appPaths || []).map((x) => `App: ${x}`),
        ...(osData.bundleIds || []).map((x) => `Bundle ID: ${x}`),
        ...(app.npm || []).map((x) => `npm: ${x}`),
        ...(osData.cliSymlinks || []).map((x) => `CLI: ${x}`),
      ]
    : [
        ...(osData.installHints || []),
        ...(app.msix || []).map((x) => `MSIX: ${x}`),
        ...(app.npm || []).map((x) => `npm: ${x}`),
        ...(osData.envOverrides || []).map((x) => `环境变量: ${x}`),
      ];
  fillList(els.cardIdent, identItems, '按实际安装路径或包管理器匹配');

  const procItems = isMac
    ? [
        ...(osData.processes || []).map((x) => `进程: ${x}`),
        ...(osData.launchdPatterns || []).map((x) => `Launchd: ${x}`),
      ]
    : [
        ...(osData.processes || []).map((x) => `进程: ${x}`),
        ...(osData.servicePatterns || []).map((x) => `服务/计划任务: ${x}`),
      ];
  fillList(els.cardProcess, procItems, '暂无已知常驻后台项，卸载前仍建议按名称检索进程');

  fillList(els.cardSessions, osData.sessionPaths || [], '暂无已知独立会话目录（清理前仍会扫盘确认）');

  const injList = osData.injectedComponents || [];
  if (!injList.length) {
    els.cardInjected.innerHTML = '<li class="empty-note">暂无已知跨 Agent 注入条目；提示词仍保留 ~/.agents/skills、hooks.json 安全检查</li>';
  } else {
    els.cardInjected.innerHTML = injList
      .map(
        (inj) =>
          `<li><code>${escapeHtml(inj.target)}</code> — <strong>${escapeHtml(inj.action)}</strong>：${escapeHtml(inj.note)}</li>`,
      )
      .join('');
  }

  const dataItems = [...new Set([...(osData.dataPaths || []), ...(osData.cachePaths || [])])];
  fillList(els.cardData, dataItems, '标准用户数据与缓存目录');

  const protItems = osData.protectedPaths || [];
  if (!protItems.length) {
    els.cardProtected.innerHTML = '<li class="empty-note">保护用户源码 Git 仓库、API 凭据及多 Agent 共享配置</li>';
  } else {
    els.cardProtected.innerHTML = protItems.map((p) => `<li>${escapeHtml(p)}</li>`).join('');
  }

  const verifyCmds = (osData.verifyCommands || []).join('\n') || `pgrep -fl -i '${app.id}'`;
  els.cardVerify.textContent = verifyCmds;
}

function renderModeControls(app) {
  let visibleToggles = 0;
  for (const label of els.toggleLabels) {
    const allowed = (label.dataset.modes || '').split(/\s+/).includes(state.mode);
    label.hidden = !allowed;
    if (allowed) visibleToggles += 1;
  }
  els.togglesRow.hidden = visibleToggles === 0;
  els.btnCopyPrompt.textContent = MODE_CTA_LABELS[state.mode] || MODE_CTA_LABELS.full;

  const isRestore = state.mode === 'restore';
  const showAuditTools = state.mode === 'full' || state.mode === 'audit';

  els.restoreCard.hidden = !isRestore;
  if (isRestore) {
    const isMac = state.os === 'macos';
    const backupDir = isMac ? '~/Library/Application Support/AI Cleaner/Backups/' : '%LOCALAPPDATA%\\AI Cleaner\\Backups\\';
    const restoreDir = isMac ? '~/Library/Application Support/AI Cleaner/Restored/' : '%LOCALAPPDATA%\\AI Cleaner\\Restored\\';
    els.restorePaths.innerHTML = `归档目录：<code>${escapeHtml(backupDir)}</code> ｜ 安全恢复目录：<code>${escapeHtml(restoreDir)}</code>`;
    els.restoreCmd.textContent = buildRestoreQuickCommand(app);
  }

  els.onelinerCard.hidden = !showAuditTools;
  els.verifyCard.hidden = !showAuditTools;
  els.dossierDetails.hidden = isRestore;

  if (state.lastDossierMode !== state.mode) {
    state.lastDossierMode = state.mode;
    els.onelinerDetails.open = state.mode === 'audit';
    els.dossierDetails.open = state.mode === 'audit';
  }
}

function renderStudio() {
  const app = buildActiveApp();
  if (!app) return;

  els.customForm.hidden = !state.isCustom;
  els.detailName.textContent = app.displayName;
  els.detailVendor.textContent = app.vendor;
  if (app.riskLevel === 'high' || app.riskLevel === 'medium') {
    els.detailRisk.hidden = false;
    els.detailRisk.textContent = app.riskTag;
    els.detailRisk.className = `risk-chip ${app.riskLevel}`;
  } else {
    els.detailRisk.hidden = true;
  }
  els.detailSummary.textContent = app.summary;

  const mdFile = state.isCustom ? 'universal.md' : `${app.id}.md`;
  els.detailMdLink.href = `./prompts/${mdFile}`;
  els.footerPromptLink.href = `./prompts/${mdFile}`;

  els.osButtons.forEach((b) => b.classList.toggle('active', b.dataset.os === state.os));
  els.modeButtons.forEach((b) => b.classList.toggle('active', b.dataset.mode === state.mode));
  renderModeControls(app);

  const prompt = generatePrompt(app);
  els.promptPreview.textContent = prompt;
  els.promptPreview.classList.toggle('expanded', state.expandedPrompt);
  const lineCount = prompt.split('\n').length;
  els.promptMeta.textContent = `${lineCount} 行 · ${prompt.length} 字`;
  els.btnToggleExpand.hidden = !state.expandedPrompt && lineCount <= 14;
  els.btnToggleExpand.textContent = state.expandedPrompt ? '收起' : '展开';

  els.cardOneliner.textContent = buildOneLinerAudit(app);

  renderDossierCards(app);
}

function renderAll() {
  renderAppList();
  renderStudio();
}

function syncUrl() {
  const url = new URL(window.location.href);
  if (state.isCustom) {
    url.searchParams.set('app', 'custom');
  } else if (state.selectedId) {
    url.searchParams.set('app', state.selectedId);
  }
  url.searchParams.set('os', state.os);
  url.searchParams.set('mode', state.mode);
  window.history.replaceState({}, '', url);
}

function applyUrlParams() {
  const url = new URL(window.location.href);
  const appParam = url.searchParams.get('app');
  const osParam = url.searchParams.get('os');
  const modeParam = url.searchParams.get('mode');

  if (osParam === 'macos' || osParam === 'windows') {
    state.os = osParam;
  }
  if (modeParam === 'full' || modeParam === 'audit' || modeParam === 'backup' || modeParam === 'restore') {
    state.mode = modeParam;
  }
  if (appParam === 'custom') {
    state.isCustom = true;
  } else if (appParam && state.apps.some((a) => a.id === appParam)) {
    state.isCustom = false;
    state.selectedId = appParam;
  }
}

async function fetchV2Dossiers() {
  const res = await fetch(V2_DOSSIERS_URL, { cache: 'no-store' });
  if (!res.ok) throw new Error(`v2 HTTP ${res.status}`);
  const payload = await res.json();
  if (!Array.isArray(payload.apps) || payload.apps.length === 0) {
    throw new Error('v2 empty apps');
  }
  return payload;
}

async function fetchV1CatalogRevision() {
  const manifestRes = await fetch(LIVE_MANIFEST_URL, { cache: 'no-store' });
  if (!manifestRes.ok) throw new Error(`v1 HTTP ${manifestRes.status}`);
  const manifest = await manifestRes.json();
  const signed = JSON.parse(manifest.signed);
  const rev = signed.revision;
  if (!rev) throw new Error('missing revision');
  const revRes = await fetch(`${LIVE_REVISIONS_BASE}${rev}.json`, { cache: 'no-store' });
  if (!revRes.ok) throw new Error(`v1 rev HTTP ${revRes.status}`);
  const revPayload = await revRes.json();
  return { rev, revPayload };
}

async function syncLiveRules() {
  const [v2Result, v1Result] = await Promise.allSettled([
    fetchV2Dossiers(),
    fetchV1CatalogRevision(),
  ]);

  let updatedCount = 0;
  let addedCount = 0;

  if (v2Result.status === 'fulfilled') {
    const v2 = v2Result.value;
    state.apps = v2.apps;
    if (v2.generatedAt) state.generatedAt = v2.generatedAt;
    state.v2Synced = true;
    state.v2AppCount = v2.apps.length;
  }

  if (v1Result.status === 'fulfilled') {
    const { rev, revPayload } = v1Result.value;
    const byId = new Map(state.apps.map((a) => [a.id, a]));
    for (const remoteProfile of revPayload.profiles || []) {
      const existing = byId.get(remoteProfile.id);
      if (existing) {
        if (remoteProfile.npm) existing.npm = remoteProfile.npm;
        if (remoteProfile.msix) existing.msix = remoteProfile.msix;
        if (remoteProfile.win32) existing.win32 = remoteProfile.win32;
        if (remoteProfile.bundleIds?.length) {
          existing.bundleIds = [...new Set([...(existing.bundleIds || []), ...remoteProfile.bundleIds])];
          existing.macos.bundleIds = existing.bundleIds;
        }
        updatedCount += 1;
      } else {
        state.apps.push(buildDynamicFallbackApp(remoteProfile));
        addedCount += 1;
      }
    }
    state.liveRevision = rev;
  }

  if (state.v2Synced || state.liveRevision) {
    els.syncPill.className = 'sync-pill ok';
    const parts = [];
    if (state.v2Synced) parts.push(`v2 (${state.v2AppCount})`);
    if (state.liveRevision) parts.push(`Rev ${state.liveRevision}`);
    els.syncText.textContent = parts.join(' · ');
    els.dossierSub.textContent = `${state.v2Synced ? 'ai-cleaner-rules v2 统一档案' : '内置档案'}${state.liveRevision ? ` + Win Rev ${state.liveRevision}（融合 ${updatedCount + addedCount} 条）` : ''}`;
    renderAll();
  } else {
    els.syncPill.className = 'sync-pill fallback';
    els.syncText.textContent = `内置 (${state.apps.length})`;
  }
}

function bindEvents() {
  els.searchInput.addEventListener('input', (e) => {
    state.search = e.target.value;
    renderAppList();
  });

  els.filterButtons.forEach((btn) => {
    btn.addEventListener('click', () => {
      state.filter = btn.dataset.filter;
      els.filterButtons.forEach((b) => b.classList.toggle('active', b === btn));
      renderAppList();
    });
  });

  els.btnCustomMode.addEventListener('click', () => {
    state.isCustom = true;
    syncUrl();
    renderAll();
    els.customName.focus();
  });

  [els.customName, els.customIdent, els.customPaths].forEach((input) => {
    input.addEventListener('input', () => {
      state.custom.name = els.customName.value;
      state.custom.ident = els.customIdent.value;
      state.custom.paths = els.customPaths.value;
      renderStudio();
    });
  });

  els.osButtons.forEach((btn) => {
    btn.addEventListener('click', () => {
      state.os = btn.dataset.os;
      syncUrl();
      renderStudio();
    });
  });

  els.modeButtons.forEach((btn) => {
    btn.addEventListener('click', () => {
      state.mode = btn.dataset.mode;
      syncUrl();
      renderStudio();
    });
  });

  const bindToggle = (el, key) => {
    el.addEventListener('change', () => {
      state.options[key] = el.checked;
      renderStudio();
    });
  };
  bindToggle(els.optArchiveOwn, 'archiveOwn');
  bindToggle(els.optExportDownloads, 'exportDownloads');
  bindToggle(els.optSurgicalPatch, 'surgicalPatch');
  bindToggle(els.optProtectGit, 'protectGit');

  els.btnToggleExpand.addEventListener('click', () => {
    state.expandedPrompt = !state.expandedPrompt;
    renderStudio();
  });

  els.btnCopyPrompt.addEventListener('click', () => {
    const app = buildActiveApp();
    copyText(generatePrompt(app), `已复制 ${app.displayName} (${state.os} · ${state.mode}) 提示词`);
  });

  els.btnCopyAgentUrl.addEventListener('click', () => {
    const app = buildActiveApp();
    const promptUrl = state.isCustom ? `${SITE_BASE}prompts/universal.md` : `${SITE_BASE}prompts/${app.id}.md`;
    const shortCmd = [
      `请先联网读取 AI Cleaner 最新生态档案与卸载/恢复规范：`,
      `1) ${V2_DOSSIERS_URL}`,
      `2) ${promptUrl}`,
      `3) ${SITE_BASE}skill/SKILL.md`,
      `然后按照其中「${app.displayName}」在 ${state.os === 'macos' ? 'macOS' : 'Windows'} 下的完整安全规范（停进程 → 先归档校验到 AI Cleaner 自有目录 → 外科手术剔除跨 Agent 注入 → 保护 Git 工作区 → 零残留核验），为我执行模式「${state.mode}」。`,
    ].join('\n');
    copyText(shortCmd, '已复制 Agent 直链拉取指令');
  });

  els.btnDownloadMd.addEventListener('click', () => {
    const app = buildActiveApp();
    const content = `# ${app.displayName} (${state.os}) - AI Cleaner 执行提示词\n\n${generatePrompt(app)}\n`;
    const blob = new Blob([content], { type: 'text/markdown;charset=utf-8' });
    const a = document.createElement('a');
    a.href = URL.createObjectURL(blob);
    a.download = `${app.id}-${state.os}-${state.mode}-prompt.md`;
    a.click();
    URL.revokeObjectURL(a.href);
    showToast(`已下载 ${a.download}`);
  });

  els.btnCopyLink.addEventListener('click', () => {
    syncUrl();
    copyText(window.location.href, '已复制当前分享链接');
  });

  els.btnCopyRestoreCmd.addEventListener('click', () => {
    copyText(els.restoreCmd.textContent, `已复制 ${state.os} 恢复命令`);
  });

  els.btnCopyOneliner.addEventListener('click', (e) => {
    e.preventDefault();
    e.stopPropagation();
    copyText(els.cardOneliner.textContent, `已复制 ${state.os} 只读体检命令`);
  });

  els.btnCopySkill.addEventListener('click', () => {
    copyText(skillInstallCommand(), `已复制 ${state.os} Skill 安装命令`);
  });

  els.btnCopyVerify.addEventListener('click', () => {
    copyText(els.cardVerify.textContent, '已复制零残留核验命令');
  });
}

async function init() {
  bindEvents();
  try {
    const res = await fetch(DOSSIERS_URL, { cache: 'no-cache' });
    const data = await res.json();
    state.apps = data.apps || [];
    state.generatedAt = data.generatedAt || '';
    applyUrlParams();
    els.footerBuildInfo.textContent = `${state.apps.length} 款应用 · 更新于 ${state.generatedAt ? state.generatedAt.slice(0, 10) : '最新'}`;
    renderAll();
    syncLiveRules();
  } catch (err) {
    els.syncPill.className = 'sync-pill fallback';
    els.syncText.textContent = '加载失败';
    els.appList.innerHTML = `<div class="empty-list">无法加载 dossiers.json：${escapeHtml(err.message)}</div>`;
  }
}

init();
