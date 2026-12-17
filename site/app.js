const DOSSIERS_URL = './data/dossiers.json';
const V2_DOSSIERS_URL = 'https://down1982.github.io/ai-cleaner-rules/v2/dossiers/latest.json';
const LIVE_MANIFEST_URL = 'https://down1982.github.io/ai-cleaner-rules/v1/rules/windows/stable/manifest.json';
const LIVE_REVISIONS_BASE = 'https://down1982.github.io/ai-cleaner-rules/v1/rules/windows/stable/revisions/';
const SITE_BASE = 'https://down1982.github.io/ai-cleaner/';

const prefs = window.AICleanerPrefs;

const WB_I18N = {
  zh: {
    pageTitle: 'AI Cleaner · 生态档案与提示词工作台',
    metaDesc: '无需下载桌面端，直接获取最新 AI 应用生态档案（macOS / Windows）、安全卸载、只读体检与归档恢复提示词。',
    syncing: '同步中…',
    syncBuiltin: (n) => `内置 (${n})`,
    syncFailed: '加载失败',
    syncTitle: '实时同步 ai-cleaner-rules v2 统一档案与 v1 签名规则库',
    copySkill: '复制 Skill',
    navHome: '首页',
    navDossiers: '档案 JSON',
    navDesktop: '下载桌面端',
    langBtn: 'EN',
    langAria: 'Switch to English',
    themeToLightAria: '切换浅色主题',
    themeToDarkAria: '切换暗黑主题',
    appSelectAria: '选择目标应用',
    searchPlaceholder: (n) => `筛选 ${n} 款应用…`,
    searchAria: '筛选应用',
    osAria: '目标系统',
    loading: '加载中…',
    rawMd: '原始 .md ↗',
    customNameLabel: '目标应用名称 *',
    customNamePlaceholder: '例如：Raycast / Notion',
    customDefaultName: '自定义目标应用',
    customIdentLabel: 'Bundle ID / npm 包（可选）',
    customIdentPlaceholder: 'com.example.app 或 @scope/cli',
    customPathsLabel: '已知数据路径（可选）',
    modeFull: '卸载',
    modeAudit: '体检',
    modeBackup: '备份会话',
    modeRestore: '恢复归档',
    optArchiveOwn: '归档至自有目录',
    optExportDownloads: '导出会话到下载',
    optSurgicalPatch: '修补跨 Agent 注入',
    optProtectGit: '保护 Git 与凭据',
    ctaFull: '一键复制完整卸载提示词',
    ctaAudit: '一键复制只读体检提示词',
    ctaBackup: '一键复制会话导出提示词',
    ctaRestore: '一键复制安全恢复提示词',
    copyAgentUrl: '复制直链',
    downloadMd: '下载 .md',
    copyCmd: '复制命令',
    copyRestoreCmd: '复制恢复命令',
    copyAuditCmd: '复制体检命令',
    auxRestoreTitle: '本地归档位置与 CLI 快捷恢复',
    auxRestoreDesc: (b, r) => `归档：<code>${b}</code> ｜ 安全恢复：<code>${r}</code>`,
    auxAuditTitle: '无需 AI Agent · 一行本机只读体检命令',
    auxAuditDesc: '纯只读命令：不删除或修改任何文件，直接扫描进程、自启项、目录体积与注入引用',
    dossierHeading: (name, osLabel) => `查看 ${name} · ${osLabel} 生态档案明细`,
    dossierSubDefault: '内置档案 + 云端同步',
    dossierSubLive: (v2Synced, rev, merged) =>
      `${v2Synced ? 'ai-cleaner-rules v2 统一档案' : '内置档案'}${rev ? ` + Win Rev ${rev}（融合 ${merged} 条）` : ''}`,
    cardIdentTitle: '识别标识与安装入口',
    cardProcessTitle: '进程与后台驻留项',
    cardSessionsTitle: '本地会话与记忆目录',
    cardInjectedTitle: '跨 Agent 注入与外科手术修补',
    cardDataTitle: '应用数据、缓存与残留路径',
    cardProtectedTitle: '防误删保护红线',
    cardVerifyTitle: '卸载后零残留核验命令',
    emptyIdent: '按实际安装路径或包管理器匹配',
    emptyProc: '暂无已知常驻后台项，卸载前仍建议按名称检索进程',
    emptySessions: '暂无已知独立会话目录（清理前仍会扫盘确认）',
    emptyInjected: '暂无已知跨 Agent 注入条目；提示词仍保留 ~/.agents/skills、hooks.json 安全检查',
    emptyData: '标准用户数据与缓存目录',
    emptyProtected: '保护用户源码 Git 仓库、API 凭据及多 Agent 共享配置',
    bucketHigh: '高侵入 · 跨 Agent 注入',
    bucketDesktop: '桌面端与 IDE',
    bucketCli: 'CLI 与辅助工具',
    bucketCustomGroup: '自定义',
    customOptionLabel: '+ 自定义任意应用…',
    customVendor: '自定义应用',
    customRiskTag: '自定义扫描模式',
    customSummary: (name) => `针对本机「${name}」的抽丝剥茧卸载方案：先定位主程序、守护进程与跨 Agent 注入，再统一归档校验与清理。`,
    fallbackVendor: '社区规则',
    fallbackRiskTag: '云端 rules 同步',
    fallbackSummary: (id) => `由云端 ai-cleaner-rules 实时同步的识别规则（${id}）。`,
    footerPrefix: 'Agent 直连：',
    footerV2: 'v2 云端档案',
    footerLocalJson: '本地 JSON',
    footerSubmit: '投稿新档案',
    footerBuildInfo: (count, date) => `${count} 款应用 · 更新于 ${date || '最新'}`,
    promptMeta: (lines, chars) => `${lines} 行 · ${chars} 字`,
    toastCopiedPrompt: (name, os, mode) => `已复制 ${name} (${os} · ${mode}) 提示词`,
    toastCopiedAgentUrl: '已复制 Agent 直链拉取指令',
    toastDownloadedMd: (file) => `已下载 ${file}`,
    toastCopiedAux: (os, isRestore) => `已复制 ${os} ${isRestore ? '恢复命令' : '只读体检命令'}`,
    toastCopiedSkill: (os) => `已复制 ${os} Skill 安装命令`,
    labelEnv: '环境变量',
    labelProc: '进程',
    labelService: '服务/计划任务',
  },
  en: {
    pageTitle: 'AI Cleaner · Ecosystem Dossiers & Prompt Workbench',
    metaDesc: 'Get up-to-date AI app ecosystem dossiers (macOS / Windows), safe uninstall, read-only audit, and verified restore prompts without downloading a desktop app.',
    syncing: 'Syncing…',
    syncBuiltin: (n) => `Built-in (${n})`,
    syncFailed: 'Load failed',
    syncTitle: 'Live sync with ai-cleaner-rules v2 unified dossiers & v1 signed rules',
    copySkill: 'Copy Skill',
    navHome: 'Home',
    navDossiers: 'Dossiers JSON',
    navDesktop: 'Desktop App',
    langBtn: '中文',
    langAria: '切换为中文',
    themeToLightAria: 'Switch to light theme',
    themeToDarkAria: 'Switch to dark theme',
    appSelectAria: 'Select target application',
    searchPlaceholder: (n) => `Filter ${n} apps…`,
    searchAria: 'Filter applications',
    osAria: 'Target OS',
    loading: 'Loading…',
    rawMd: 'Raw .md ↗',
    customNameLabel: 'Target App Name *',
    customNamePlaceholder: 'e.g. Raycast / Notion',
    customDefaultName: 'Custom Target App',
    customIdentLabel: 'Bundle ID / npm package (optional)',
    customIdentPlaceholder: 'com.example.app or @scope/cli',
    customPathsLabel: 'Known Data Paths (optional)',
    modeFull: 'Uninstall',
    modeAudit: 'Audit',
    modeBackup: 'Backup',
    modeRestore: 'Restore',
    optArchiveOwn: 'Archive to AI Cleaner dir',
    optExportDownloads: 'Export sessions to Downloads',
    optSurgicalPatch: 'Patch cross-agent injections',
    optProtectGit: 'Protect Git repos & credentials',
    ctaFull: 'Copy Full Uninstall Prompt',
    ctaAudit: 'Copy Read-Only Audit Prompt',
    ctaBackup: 'Copy Session Backup Prompt',
    ctaRestore: 'Copy Safe Restore Prompt',
    copyAgentUrl: 'Copy Agent Link',
    downloadMd: 'Download .md',
    copyCmd: 'Copy Command',
    copyRestoreCmd: 'Copy Restore Cmd',
    copyAuditCmd: 'Copy Audit Cmd',
    auxRestoreTitle: 'Local Archive Path & CLI Quick Restore',
    auxRestoreDesc: (b, r) => `Backups: <code>${b}</code> | Safe Restore: <code>${r}</code>`,
    auxAuditTitle: 'No Agent Needed · One-Line Read-Only Audit Command',
    auxAuditDesc: 'Strictly read-only: scans running processes, startup jobs, disk sizes, and cross-agent references without modifying anything',
    dossierHeading: (name, osLabel) => `Inspect ${name} · ${osLabel} Ecosystem Dossier`,
    dossierSubDefault: 'Built-in dossiers + cloud sync',
    dossierSubLive: (v2Synced, rev, merged) =>
      `${v2Synced ? 'ai-cleaner-rules v2 unified dossiers' : 'Built-in dossiers'}${rev ? ` + Win Rev ${rev} (${merged} merged)` : ''}`,
    cardIdentTitle: 'Identifiers & Install Entries',
    cardProcessTitle: 'Processes & Background Services',
    cardSessionsTitle: 'Local Sessions & Memory Paths',
    cardInjectedTitle: 'Cross-Agent Injections & Surgical Patches',
    cardDataTitle: 'App Data, Caches & Leftover Paths',
    cardProtectedTitle: 'Protection Redlines',
    cardVerifyTitle: 'Post-Uninstall Zero-Leftover Verification',
    emptyIdent: 'Match by installation path or package manager',
    emptyProc: 'No known persistent daemons; still check active processes before removal',
    emptySessions: 'No dedicated session path recorded (scan disk before cleanup)',
    emptyInjected: 'No known cross-agent injection recorded; still inspect ~/.agents/skills and hooks.json',
    emptyData: 'Standard user data and cache directories',
    emptyProtected: 'Protect user Git repositories, API credentials, and shared agent configs',
    bucketHigh: 'High Impact · Cross-Agent Injections',
    bucketDesktop: 'Desktop & IDEs',
    bucketCli: 'CLI & Helpers',
    bucketCustomGroup: 'Custom',
    customOptionLabel: '+ Custom any app…',
    customVendor: 'Custom App',
    customRiskTag: 'Custom Scan Mode',
    customSummary: (name) => `Deep uninstall plan for "${name}": locate binaries, background daemons, and cross-agent injections, then archive and verify before cleanup.`,
    fallbackVendor: 'Community Rule',
    fallbackRiskTag: 'Live rules sync',
    fallbackSummary: (id) => `Live detection rule synced from ai-cleaner-rules (${id}).`,
    footerPrefix: 'Agent Endpoints:',
    footerV2: 'v2 Cloud Dossiers',
    footerLocalJson: 'Local JSON',
    footerSubmit: 'Submit Dossier',
    footerBuildInfo: (count, date) => `${count} apps · Updated ${date || 'latest'}`,
    promptMeta: (lines, chars) => `${lines} lines · ${chars} chars`,
    toastCopiedPrompt: (name, os, mode) => `Copied ${name} (${os} · ${mode}) prompt`,
    toastCopiedAgentUrl: 'Copied Agent quick-fetch command',
    toastDownloadedMd: (file) => `Downloaded ${file}`,
    toastCopiedAux: (os, isRestore) => `Copied ${os} ${isRestore ? 'restore command' : 'read-only audit command'}`,
    toastCopiedSkill: (os) => `Copied ${os} Skill install command`,
    labelEnv: 'Env',
    labelProc: 'Process',
    labelService: 'Service/Task',
  },
};

function currentLang() {
  return prefs ? prefs.getLang() : 'zh';
}

function t(key, ...args) {
  const lang = currentLang();
  const dict = WB_I18N[lang] || WB_I18N.zh;
  const val = dict[key] !== undefined ? dict[key] : WB_I18N.zh[key];
  return typeof val === 'function' ? val(...args) : (val || '');
}

const state = {
  apps: [],
  generatedAt: '',
  v2Synced: false,
  v2AppCount: 0,
  liveRevision: null,
  liveMergedCount: 0,
  loadFailed: false,
  selectedId: 'orca',
  isCustom: false,
  os: detectDefaultOs(),
  mode: 'full',
  lastDossierMode: null,
  search: '',
  options: {
    archiveOwn: true,
    exportDownloads: true,
    surgicalPatch: true,
    protectGit: true,
  },
  custom: {
    name: '',
    ident: '',
    paths: '',
  },
};

const els = {
  syncPill: document.getElementById('sync-status'),
  syncText: document.getElementById('sync-status-text'),
  btnCopySkill: document.getElementById('btn-copy-skill'),
  btnLang: document.getElementById('btn-lang'),
  btnTheme: document.getElementById('btn-theme'),
  appSelect: document.getElementById('app-select'),
  searchInput: document.getElementById('search-input'),
  osSelect: document.getElementById('os-select'),
  detailName: document.getElementById('detail-name'),
  detailVendor: document.getElementById('detail-vendor'),
  detailRisk: document.getElementById('detail-risk'),
  detailSummary: document.getElementById('detail-summary'),
  detailMdLink: document.getElementById('detail-md-link'),
  customForm: document.getElementById('custom-form'),
  customName: document.getElementById('custom-name'),
  customIdent: document.getElementById('custom-ident'),
  customPaths: document.getElementById('custom-paths'),
  modeRadios: [...document.querySelectorAll('input[name="wb-mode"]')],
  modeLabels: [...document.querySelectorAll('.seg-btn[data-mode]')],
  togglesRow: document.getElementById('toggles-row'),
  toggleLabels: [...document.querySelectorAll('.toggle-item[data-modes]')],
  optArchiveOwn: document.getElementById('opt-archive-own'),
  optExportDownloads: document.getElementById('opt-export-downloads'),
  optSurgicalPatch: document.getElementById('opt-surgical-patch'),
  optProtectGit: document.getElementById('opt-protect-git'),
  btnCopyPrompt: document.getElementById('btn-copy-prompt'),
  btnCopyAgentUrl: document.getElementById('btn-copy-agent-url'),
  btnDownloadMd: document.getElementById('btn-download-md'),
  promptMeta: document.getElementById('prompt-meta'),
  promptPreview: document.getElementById('prompt-preview'),
  auxCard: document.getElementById('aux-cmd-card'),
  auxTitle: document.getElementById('aux-title'),
  auxDesc: document.getElementById('aux-desc'),
  auxCode: document.getElementById('aux-code'),
  btnCopyAux: document.getElementById('btn-copy-aux'),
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
  footerBuildInfo: document.getElementById('footer-build-info'),
  toast: document.getElementById('toast'),
  i18nNodes: [...document.querySelectorAll('[data-i18n]')],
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
    vendor: profile.win32?.[0]?.publisher || t('fallbackVendor'),
    category: profile.npm?.length ? 'cli' : 'agent-desktop',
    riskLevel: 'medium',
    riskTag: t('fallbackRiskTag'),
    summary: t('fallbackSummary', profile.id),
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
      protectedPaths: [t('emptyProtected')],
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
      protectedPaths: [t('emptyProtected')],
      verifyCommands: [`Get-Process '*${profile.id}*' -ErrorAction SilentlyContinue`],
    },
  };
}

function buildActiveApp() {
  if (state.isCustom) {
    const rawName = (state.custom.name || '').trim() || t('customDefaultName');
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
    const isEn = currentLang() === 'en';

    return {
      id: slug,
      displayName: rawName,
      vendor: t('customVendor'),
      category: 'custom',
      riskLevel: 'medium',
      riskTag: t('customRiskTag'),
      summary: t('customSummary', rawName),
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
        cliSymlinks: [
          isEn
            ? `Inspect /usr/local/bin, /opt/homebrew/bin, ~/.local/bin for ${rawName} binaries or symlinks`
            : `检查 /usr/local/bin、/opt/homebrew/bin、~/.local/bin 中与 ${rawName} 相关的命令/软链`,
        ],
        injectedComponents: [
          {
            target: '~/.agents/skills, ~/.codex/hooks.json, ~/.claude/settings.json, ~/.gemini/config/hooks.json',
            action: 'search_then_surgical_patch',
            note: isEn
              ? `Read-only search for entries belonging to ${rawName} / ${slug}; if found, archive first and remove surgically`
              : `先只读检索是否包含 ${rawName} / ${slug} 注入条目；若有，先归档再做结构化剔除`,
          },
        ],
        protectedPaths: isEn
          ? [
              'User code repositories or worktrees containing .git (never delete automatically)',
              'Standalone helper scripts and shared configs unrelated to the target app',
            ]
          : [
              '包含 .git 的用户代码仓库或 worktree（严禁自动删除）',
              '独立代理脚本及非目标应用的共享配置目录',
            ],
        verifyCommands: [
          `pgrep -fl -i '${rawName}' || echo 'NO_TARGET_PROCESS'`,
          `ls -la ~/Library/LaunchAgents /Library/LaunchAgents /Library/LaunchDaemons 2>/dev/null | grep -i '${slug}' || echo 'NO_LAUNCHD'`,
        ],
      },
      windows: {
        installHints: [rawIdent || (isEn ? `Search Win32 / MSIX / npm for ${rawName}` : `Win32 / MSIX / npm 搜索 ${rawName}`)],
        processes: [`${rawName}.exe`],
        servicePatterns: [`*${rawName}*`],
        sessionPaths: rawPaths,
        dataPaths: [`%APPDATA%\\${rawName}`, `%LOCALAPPDATA%\\${rawName}`, ...rawPaths],
        cachePaths: [`%LOCALAPPDATA%\\${rawName}\\Cache`],
        envOverrides: [],
        injectedComponents: [
          {
            target: '%USERPROFILE%\\.agents\\skills, .codex\\hooks.json, .claude\\settings.json',
            action: 'search_then_surgical_patch',
            note: isEn
              ? 'Remove only entries explicitly belonging to the target app'
              : '仅移除明确属于目标应用的注入项',
          },
        ],
        protectedPaths: isEn
          ? ['User code repositories, credentials, and shared agent configs']
          : ['用户代码仓库、凭据与共享 Agent 配置'],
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
  if (!q) return state.apps;
  return state.apps.filter((app) => {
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
  const isEn = currentLang() === 'en';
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
  const downloadsExport = isEn
    ? state.os === 'macos'
      ? `~/Downloads/${app.displayName}-sessions-<YYYYMMDD>.zip`
      : `%USERPROFILE%\\Downloads\\${app.displayName}-sessions-<YYYYMMDD>.zip`
    : state.os === 'macos'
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
        (inj, i) => `   ${i + 1}. \`${inj.target}\` (${inj.action}): ${inj.note}`,
      )
    : [
        isEn
          ? '   - Read-only inspect `~/.agents/skills`, `~/.codex/hooks.json`, `~/.claude/settings.json`, and `~/.gemini/config/hooks.json` for entries added by the target app.'
          : '   - 只读检索 `~/.agents/skills`、`~/.codex/hooks.json`、`~/.claude/settings.json`、`~/.gemini/config/hooks.json` 是否存在目标应用写入的条目。',
      ];

  const protectedLines = (osData.protectedPaths || []).length
    ? osData.protectedPaths
    : [
        isEn
          ? 'User Git repositories/worktrees, OAuth/API credentials, and unrelated helper scripts'
          : '包含 `.git` 的用户代码仓库/worktree、OAuth/API 凭据与无关第三方脚本',
      ];

  const verifyLines = (osData.verifyCommands || []).length
    ? osData.verifyCommands
    : [`pgrep -fl -i '${app.id}'`];

  const sep = isEn ? ', ' : '、';

  if (isEn) {
    if (state.mode === 'audit') {
      return [
        `Act as a local read-only forensics assistant and perform a complete ecosystem leftover audit for **${app.displayName}** (id: \`${app.id}\`) on my **${osName}** machine.`,
        `**Strictly Read-Only**: Inspect and summarize only. Do NOT delete, move, or modify any files, registry keys, configs, or processes.`,
        '',
        `1. **Reference Latest Dossier (Optional)**: If network access is permitted, cross-check \`${app.id}\` in \`${V2_DOSSIERS_URL}\` (or \`${SITE_BASE}data/dossiers.json\`); otherwise inspect strictly from local evidence.`,
        `2. **Verify App & Package Sources**:`,
        `   - Expected identifiers: ${identSummary.length ? identSummary.map((x) => `\`${x}\``).join(sep) : app.displayName}`,
        `3. **Check Running Processes & Background Daemons**:`,
        `   - Process keywords: ${(osData.processes || [app.displayName]).map((x) => `\`${x}\``).join(sep)}`,
        `   - Background entries (${state.os === 'macos' ? 'LaunchAgent/Daemon' : 'Scheduled Tasks / Services'}): ${(state.os === 'macos' ? osData.launchdPatterns : osData.servicePatterns)?.join(sep) || app.id}`,
        `4. **Inventory Sessions, App Data, Caches & Symlinks**:`,
        `   - Key directories: ${uniquePaths.length ? uniquePaths.map((x) => `\`${x}\``).join(sep) : 'Standard app data & cache directories'}`,
        `   - Report file counts, disk sizes, last-modified timestamps, and external symlinks (never follow symlinks into external user projects).`,
        `5. **Check Cross-Agent Injections & Safety Redlines**:`,
        ...injectionLines,
        `   - **Never-Delete Redlines**: ${protectedLines.map((x) => `\`${x}\``).join('; ')}`,
        `6. **Output Format**: Summarize across 6 tables ("Main App / Packages", "Background Daemons", "Local Sessions & Memory", "Cross-Agent Injections", "Caches & Preferences", "Protected Skips") plus estimated archive size.`,
      ].join('\n');
    }

    if (state.mode === 'backup') {
      return [
        `Archive local sessions and critical configs for **${app.displayName}** (id: \`${app.id}\`) on **${osName}** ONLY. **Do NOT delete any source files or uninstall the app.**`,
        '',
        `1. **Consistency Guard**:`,
        `   - Check for active processes writing SQLite (WAL/SHM): ${(osData.processes || [app.displayName]).map((x) => `\`${x}\``).join(sep)}. Pause cleanly or use SQLite online backup / consistent snapshot if active.`,
        `2. **Paths to Export**:`,
        `   - Local sessions & memory: ${(osData.sessionPaths || []).length ? osData.sessionPaths.map((x) => `\`${x}\``).join(sep) : 'Application chat history, databases, and memory stores'}`,
        `   - Key configs (exclude heavy Cache/GPUCache/logs).`,
        `3. **Archive Destination & Verification**:`,
        state.options.archiveOwn
          ? `   - AI Cleaner unified archive directory: \`${backupRoot}${app.id}-sessions-<YYYYMMDD-HHMMSS>.zip\` with \`manifest.json\` recording each entry's \`originalPath\` and \`sha256\`.`
          : '   - Write standard archive manifest and SHA-256 checksums.',
        state.options.exportDownloads
          ? `   - Also export a portable session-only archive to Downloads: \`${downloadsExport}\`.`
          : '   - Do not output an extra copy to Downloads.',
        `4. **Integrity Check**: Verify ZIP integrity (\`unzip -t\` / SHA-256 verification) and report total file count, archive size, and path mappings.`,
      ].join('\n');
    }

    if (state.mode === 'restore') {
      return [
        `Safely verify and restore **${app.displayName}** (id: \`${app.id}\`, OS: ${osName}) from the AI Cleaner unified archive directory. Strictly follow: "Full-archive SHA-256 verification first -> non-destructive extraction by default -> .pre-restore safety backup before any in-place write".`,
        '',
        `1. **Locate Target Archive**:`,
        state.os === 'macos'
          ? `   - If AI Cleaner CLI is installed, run: \`"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" list-backups\`; otherwise inspect ZIP files matching \`${app.displayName}\` / \`${app.id}\` under \`${backupRoot}\`.`
          : `   - List matching ZIP archives for \`${app.displayName}\` / \`${app.id}\` under \`${backupRoot}\` (newest first).`,
        `2. **Per-File SHA-256 Verification (Write NOTHING before verification passes)**:`,
        state.os === 'macos'
          ? `   - Run \`"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" verify "<archive.zip>"\` or verify every entry's \`sha256\` and byte length from \`manifest.json\`.`
          : `   - Verify every entry's \`sha256\` and byte size via \`manifest.json\` (or the Desktop App Restore view).`,
        `3. **Select Restore Mode**:`,
        `   - **Mode A (Recommended · Isolated Restore, never overwrites existing files)**: Extract all or filtered files (e.g. \`hooks.json\` or \`sessions\`) into a clean folder under \`${restoreRoot}\`:\n     - CLI (macOS): \`"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" restore "<archive.zip>"\` (append \`--only hooks.json\` to filter).`,
        `   - **Mode B (In-Place Rollback, ONLY when explicitly requested)**: Write back to \`originalPath\` in \`manifest.json\` (\`schema: 2\`). Rename any existing target to \`<filename>.pre-restore.<YYYYMMDD-HHMMSS>\` first and verify zero symlink traversal:\n     - CLI (macOS): \`"/Applications/AI Cleaner.app/Contents/MacOS/ai-cleaner-cli" restore "<archive.zip>" --only hooks.json --in-place --confirm\``,
        `4. **Report**: Summarize verified file count, restored paths, and any \`.pre-restore\` backups created.`,
      ].join('\n');
    }

    // Full mode (English)
    const lines = [
      `Act as a local system cleanup and digital forensics assistant to safely and thoroughly uninstall **${app.displayName}** (id: \`${app.id}\`) on my **${osName}** machine following: "Audit -> Stop Processes -> Archive & Verify -> Deep Uninstall -> Zero-Leftover Verification". Execute step by step:`,
      '',
      `### 1. Read-Only Audit & Protection Redlines (Do NOT delete anything yet)`,
      `- **Reference Dossier**: (If online) \`${V2_DOSSIERS_URL}\` or \`${SITE_BASE}prompts/${app.id}.md\``,
      `- **Install & Package IDs**: ${identSummary.length ? identSummary.map((x) => `\`${x}\``).join(sep) : app.displayName}`,
      `- **Target Paths**: ${uniquePaths.length ? uniquePaths.map((x) => `\`${x}\``).join(sep) : 'Main binary, Application Support/AppData, Caches, Preferences'}`,
    ];

    if (state.options.protectGit) {
      lines.push(
        `- **Never-Delete Redlines (skip and report explicitly)**: ${protectedLines.join('; ')}. If a directory contains \`.git\` or personal agent scripts/credentials, **NEVER delete it**.`,
      );
    }

    lines.push(
      '',
      `### 2. Stop Processes & Background Daemons (Prevent DB corruption & respawn)`,
      state.os === 'macos'
        ? `- Stop running processes (${(osData.processes || [app.displayName]).map((x) => `\`${x}\``).join(sep)}), inspect \`~/Library/LaunchAgents\`, \`/Library/LaunchAgents\`, \`/Library/LaunchDaemons\` matching \`${(osData.launchdPatterns || [app.id]).join(' / ')}\`, and run \`launchctl bootout\` first.`
        : `- Stop processes (${(osData.processes || [app.displayName]).map((x) => `\`${x}\``).join(sep)}), and inspect Scheduled Tasks / Windows Services matching \`${(osData.servicePatterns || [app.id]).join(' / ')}\`.`,
      '',
      `### 3. Unified Archive & SHA-256 Verification (Must pass before deletion)`,
      state.options.archiveOwn
        ? `- Preserve original path mappings for every file to be removed or patched (including dotfiles, LaunchAgents, CLI targets, and original host configs) inside AI Cleaner's unified backup directory:\n  - \`${backupRoot}${app.id}-<YYYYMMDD-HHMMSS>.zip\`\n  - Write \`manifest.json\` (\`originalPath\` + \`sha256\`) and verify ZIP integrity.`
        : `- Create and verify a local backup ZIP before removing or editing any file.`,
      state.options.exportDownloads
        ? `- If local sessions, SQLite history DBs, or bot memories exist, also export a clean session-only archive to: \`${downloadsExport}\`.`
        : `- Keep sessions inside the unified archive above without creating an extra Downloads copy.`,
      '',
      `### 4. Uninstall Main App, Package Managers & CLI Symlinks`,
      state.os === 'macos'
        ? `- After archive verification passes, remove the app (${(osData.appPaths || [`/Applications/${app.displayName}.app`]).map((x) => `\`${x}\``).join(sep)}); ${app.npm?.length ? `run \`npm uninstall -g ${app.npm.join(' ')}\` if present; ` : ''}remove leftover CLI symlinks (${(osData.cliSymlinks || []).length ? osData.cliSymlinks.join(sep) : '/usr/local/bin, /opt/homebrew/bin, ~/.local/bin'}).`
        : `- After archive verification passes, run the official uninstaller (${identSummary.join(sep) || app.displayName}) and clear stale shortcuts.`,
      '',
      `### 5. ${state.options.surgicalPatch ? 'Surgically Strip Cross-Agent Injections' : 'Inspect Cross-Agent Injections (Report before editing)'}`,
      ...injectionLines,
      state.options.surgicalPatch
        ? `- **Strict Rule**: For shared files (\`hooks.json\`, \`settings.json\`, \`config.toml\`), archive them in Step 3 first, then parse JSON/TOML to **remove ONLY entries belonging to ${app.displayName}** and validate syntax immediately. Never delete the whole shared file.`
        : `- Identify and archive injected entries only; ask me before modifying shared configs.`,
      '',
      `### 6. Clean Remaining Leftovers & Run Zero-Leftover Verification`,
      `- Clean leftover caches, \`HTTPStorages\`, \`Preferences\` (\`ByHost\`), broken \`Singleton*\` symlinks, and empty parent directories (never traverse external symlinks).`,
      `- Run these verification commands and include raw output in your final report:`,
      ...verifyLines.map((cmd) => `  - \`${cmd}\``),
      `- Final summary: archive path & verification status, session export path, removed item counts, protected skips, and zero-leftover check results.`,
    );
    return lines.join('\n');
  }

  // Chinese prompts (original comprehensive phrasing)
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

  // Full mode (Chinese)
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

function renderAppSelect() {
  const filtered = getFilteredApps();
  const buckets = [
    { label: t('bucketHigh'), items: filtered.filter((a) => a.riskLevel === 'high') },
    { label: t('bucketDesktop'), items: filtered.filter((a) => a.riskLevel !== 'high' && (a.category === 'agent-desktop' || a.category === 'ide')) },
    { label: t('bucketCli'), items: filtered.filter((a) => a.riskLevel !== 'high' && a.category !== 'agent-desktop' && a.category !== 'ide') },
  ];

  const html = buckets
    .filter((b) => b.items.length > 0)
    .map(
      (b) =>
        `<optgroup label="${escapeHtml(b.label)}">${b.items
          .map((a) => `<option value="${escapeHtml(a.id)}">${escapeHtml(a.displayName)} · ${escapeHtml(a.vendor)}</option>`)
          .join('')}</optgroup>`,
    )
    .join('');

  const customGroup = `<optgroup label="${escapeHtml(t('bucketCustomGroup'))}"><option value="custom">${escapeHtml(t('customOptionLabel'))}</option></optgroup>`;
  els.appSelect.innerHTML = html + customGroup;

  if (state.isCustom) {
    els.appSelect.value = 'custom';
  } else if (filtered.some((a) => a.id === state.selectedId)) {
    els.appSelect.value = state.selectedId;
  } else if (filtered.length > 0) {
    state.selectedId = filtered[0].id;
    els.appSelect.value = state.selectedId;
  } else {
    els.appSelect.value = 'custom';
  }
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
  els.dossierHeading.textContent = t('dossierHeading', app.displayName, isMac ? 'macOS' : 'Windows');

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
        ...(osData.envOverrides || []).map((x) => `${t('labelEnv')}: ${x}`),
      ];
  fillList(els.cardIdent, identItems, t('emptyIdent'));

  const procItems = isMac
    ? [
        ...(osData.processes || []).map((x) => `${t('labelProc')}: ${x}`),
        ...(osData.launchdPatterns || []).map((x) => `Launchd: ${x}`),
      ]
    : [
        ...(osData.processes || []).map((x) => `${t('labelProc')}: ${x}`),
        ...(osData.servicePatterns || []).map((x) => `${t('labelService')}: ${x}`),
      ];
  fillList(els.cardProcess, procItems, t('emptyProc'));

  fillList(els.cardSessions, osData.sessionPaths || [], t('emptySessions'));

  const injList = osData.injectedComponents || [];
  if (!injList.length) {
    els.cardInjected.innerHTML = `<li class="empty-note">${escapeHtml(t('emptyInjected'))}</li>`;
  } else {
    els.cardInjected.innerHTML = injList
      .map(
        (inj) =>
          `<li><code>${escapeHtml(inj.target)}</code> — <strong>${escapeHtml(inj.action)}</strong>: ${escapeHtml(inj.note)}</li>`,
      )
      .join('');
  }

  const dataItems = [...new Set([...(osData.dataPaths || []), ...(osData.cachePaths || [])])];
  fillList(els.cardData, dataItems, t('emptyData'));

  const protItems = osData.protectedPaths || [];
  if (!protItems.length) {
    els.cardProtected.innerHTML = `<li class="empty-note">${escapeHtml(t('emptyProtected'))}</li>`;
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

  const ctaKeyMap = {
    full: 'ctaFull',
    audit: 'ctaAudit',
    backup: 'ctaBackup',
    restore: 'ctaRestore',
  };
  els.btnCopyPrompt.textContent = t(ctaKeyMap[state.mode] || 'ctaFull');

  const isRestore = state.mode === 'restore';
  const showAux = isRestore || state.mode === 'full' || state.mode === 'audit';

  els.auxCard.hidden = !showAux;
  els.auxCard.classList.toggle('is-restore', isRestore);

  if (isRestore) {
    const isMac = state.os === 'macos';
    const backupDir = isMac ? '~/Library/Application Support/AI Cleaner/Backups/' : '%LOCALAPPDATA%\\AI Cleaner\\Backups\\';
    const restoreDir = isMac ? '~/Library/Application Support/AI Cleaner/Restored/' : '%LOCALAPPDATA%\\AI Cleaner\\Restored\\';
    els.auxTitle.textContent = t('auxRestoreTitle');
    els.auxDesc.innerHTML = t('auxRestoreDesc', escapeHtml(backupDir), escapeHtml(restoreDir));
    els.auxCode.className = 'mono-strip';
    els.auxCode.textContent = buildRestoreQuickCommand(app);
    els.btnCopyAux.textContent = t('copyRestoreCmd');
  } else if (state.mode === 'full' || state.mode === 'audit') {
    els.auxTitle.textContent = t('auxAuditTitle');
    els.auxDesc.textContent = t('auxAuditDesc');
    els.auxCode.className = 'mono-strip dark';
    els.auxCode.textContent = buildOneLinerAudit(app);
    els.btnCopyAux.textContent = t('copyAuditCmd');
  }

  els.verifyCard.hidden = isRestore || state.mode === 'backup';
  els.dossierDetails.hidden = isRestore;

  if (state.lastDossierMode !== state.mode) {
    state.lastDossierMode = state.mode;
    els.dossierDetails.open = state.mode === 'audit';
  }
}

function renderSyncStatus() {
  if (state.loadFailed) {
    els.syncPill.className = 'sync-pill fallback';
    els.syncText.textContent = t('syncFailed');
    return;
  }
  if (state.v2Synced || state.liveRevision) {
    els.syncPill.className = 'sync-pill ok';
    const parts = [];
    if (state.v2Synced) parts.push(`v2 (${state.v2AppCount})`);
    if (state.liveRevision) parts.push(`Rev ${state.liveRevision}`);
    els.syncText.textContent = parts.join(' · ');
    els.dossierSub.textContent = t('dossierSubLive', state.v2Synced, state.liveRevision, state.liveMergedCount);
  } else if (state.apps.length > 0) {
    els.syncPill.className = 'sync-pill fallback';
    els.syncText.textContent = t('syncBuiltin', state.apps.length);
    els.dossierSub.textContent = t('dossierSubDefault');
  } else {
    els.syncText.textContent = t('syncing');
    els.dossierSub.textContent = t('dossierSubDefault');
  }
}

function applyStaticLocale() {
  document.title = t('pageTitle');
  const metaDesc = document.querySelector('meta[name="description"]');
  if (metaDesc) metaDesc.setAttribute('content', t('metaDesc'));

  els.i18nNodes.forEach((node) => {
    const key = node.dataset.i18n;
    if (key) node.textContent = t(key);
  });

  if (els.syncPill) els.syncPill.setAttribute('title', t('syncTitle'));
  if (els.appSelect) els.appSelect.setAttribute('aria-label', t('appSelectAria'));
  if (els.searchInput) {
    els.searchInput.placeholder = t('searchPlaceholder', state.apps.length || 23);
    els.searchInput.setAttribute('aria-label', t('searchAria'));
  }
  if (els.osSelect) els.osSelect.setAttribute('aria-label', t('osAria'));

  if (els.customName) {
    els.customName.placeholder = t('customNamePlaceholder');
    if (!state.custom.name) {
      els.customName.value = t('customDefaultName');
    }
  }
  if (els.customIdent) els.customIdent.placeholder = t('customIdentPlaceholder');

  if (els.btnLang) {
    els.btnLang.textContent = t('langBtn');
    els.btnLang.setAttribute('aria-label', t('langAria'));
  }
  if (els.btnTheme && prefs) {
    const isDark = prefs.getTheme() === 'dark';
    els.btnTheme.setAttribute('aria-label', isDark ? t('themeToLightAria') : t('themeToDarkAria'));
  }

  if (state.apps.length > 0 && els.footerBuildInfo) {
    els.footerBuildInfo.textContent = t('footerBuildInfo', state.apps.length, state.generatedAt ? state.generatedAt.slice(0, 10) : '');
  }

  renderSyncStatus();
}

function renderStudio() {
  const app = buildActiveApp();
  if (!app) return;

  els.osSelect.value = state.os;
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

  els.modeLabels.forEach((label) => {
    label.classList.toggle('active', label.dataset.mode === state.mode);
  });
  els.modeRadios.forEach((radio) => {
    radio.checked = radio.value === state.mode;
  });

  renderModeControls(app);

  const prompt = generatePrompt(app);
  els.promptPreview.textContent = prompt;
  const lineCount = prompt.split('\n').length;
  els.promptMeta.textContent = t('promptMeta', lineCount, prompt.length);

  renderDossierCards(app);
}

function renderAll() {
  applyStaticLocale();
  renderAppSelect();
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
  const nameParam = url.searchParams.get('name');

  if (osParam === 'macos' || osParam === 'windows') {
    state.os = osParam;
  }
  if (modeParam === 'full' || modeParam === 'audit' || modeParam === 'backup' || modeParam === 'restore') {
    state.mode = modeParam;
  }
  if (appParam === 'custom') {
    state.isCustom = true;
    if (nameParam && nameParam.trim()) {
      state.custom.name = nameParam.trim();
      if (els.customName) {
        els.customName.value = state.custom.name;
      }
    }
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

function mergeApps(baseApps, remoteApps) {
  const byId = new Map();
  (baseApps || []).forEach((app) => {
    if (app && app.id) byId.set(app.id, app);
  });
  (remoteApps || []).forEach((app) => {
    if (app && app.id) byId.set(app.id, app);
  });
  return Array.from(byId.values());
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
    state.apps = mergeApps(state.apps, v2.apps);
    if (v2.generatedAt) state.generatedAt = v2.generatedAt;
    state.v2Synced = true;
    state.v2AppCount = state.apps.length;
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
    state.liveMergedCount = updatedCount + addedCount;
  }

  if (state.v2Synced || state.liveRevision) {
    renderAll();
  } else {
    renderSyncStatus();
  }
}

function bindEvents() {
  if (els.btnLang && prefs) {
    els.btnLang.addEventListener('click', () => {
      prefs.toggleLang();
    });
  }

  if (els.btnTheme && prefs) {
    els.btnTheme.addEventListener('click', () => {
      prefs.toggleTheme();
    });
  }

  if (prefs) {
    prefs.subscribe(() => {
      renderAll();
    });
  }

  els.appSelect.addEventListener('change', () => {
    const val = els.appSelect.value;
    if (val === 'custom') {
      state.isCustom = true;
      syncUrl();
      renderStudio();
      els.customName.focus();
    } else {
      state.isCustom = false;
      state.selectedId = val;
      syncUrl();
      renderStudio();
    }
  });

  els.searchInput.addEventListener('input', (e) => {
    state.search = e.target.value;
    const filtered = getFilteredApps();
    if (state.search.trim() && filtered.length > 0) {
      state.isCustom = false;
      state.selectedId = filtered[0].id;
    } else if (!state.search.trim() && state.isCustom) {
      state.isCustom = false;
    }
    syncUrl();
    renderAll();
  });

  els.osSelect.addEventListener('change', () => {
    state.os = els.osSelect.value;
    syncUrl();
    renderStudio();
  });

  [els.customName, els.customIdent, els.customPaths].forEach((input) => {
    input.addEventListener('input', () => {
      state.custom.name = els.customName.value;
      state.custom.ident = els.customIdent.value;
      state.custom.paths = els.customPaths.value;
      renderStudio();
    });
  });

  els.modeRadios.forEach((radio) => {
    radio.addEventListener('change', () => {
      if (radio.checked) {
        state.mode = radio.value;
        syncUrl();
        renderStudio();
      }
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

  els.btnCopyPrompt.addEventListener('click', () => {
    const app = buildActiveApp();
    copyText(generatePrompt(app), t('toastCopiedPrompt', app.displayName, state.os, state.mode));
  });

  els.btnCopyAgentUrl.addEventListener('click', () => {
    const app = buildActiveApp();
    const promptUrl = state.isCustom ? `${SITE_BASE}prompts/universal.md` : `${SITE_BASE}prompts/${app.id}.md`;
    const osLabel = state.os === 'macos' ? 'macOS' : 'Windows';
    const shortCmd = currentLang() === 'en'
      ? [
          `Fetch the latest AI Cleaner ecosystem dossiers and safe cleanup/restore rules first:`,
          `1) ${V2_DOSSIERS_URL}`,
          `2) ${promptUrl}`,
          `3) ${SITE_BASE}skill/SKILL.md`,
          `Then execute mode "${state.mode}" for "${app.displayName}" on ${osLabel} following the full safety sequence (stop processes -> archive & verify SHA-256 -> surgically strip cross-agent injections -> protect Git workspaces -> verify zero leftovers).`,
        ].join('\n')
      : [
          `请先联网读取 AI Cleaner 最新生态档案与卸载/恢复规范：`,
          `1) ${V2_DOSSIERS_URL}`,
          `2) ${promptUrl}`,
          `3) ${SITE_BASE}skill/SKILL.md`,
          `然后按照其中「${app.displayName}」在 ${osLabel} 下的完整安全规范（停进程 → 先归档校验到 AI Cleaner 自有目录 → 外科手术剔除跨 Agent 注入 → 保护 Git 工作区 → 零残留核验），为我执行模式「${state.mode}」。`,
        ].join('\n');
    copyText(shortCmd, t('toastCopiedAgentUrl'));
  });

  els.btnDownloadMd.addEventListener('click', () => {
    const app = buildActiveApp();
    const heading = currentLang() === 'en'
      ? `# ${app.displayName} (${state.os}) - AI Cleaner Execution Prompt`
      : `# ${app.displayName} (${state.os}) - AI Cleaner 执行提示词`;
    const content = `${heading}\n\n${generatePrompt(app)}\n`;
    const blob = new Blob([content], { type: 'text/markdown;charset=utf-8' });
    const a = document.createElement('a');
    a.href = URL.createObjectURL(blob);
    a.download = `${app.id}-${state.os}-${state.mode}-prompt.md`;
    a.click();
    URL.revokeObjectURL(a.href);
    showToast(t('toastDownloadedMd', a.download));
  });

  els.btnCopyAux.addEventListener('click', () => {
    copyText(els.auxCode.textContent, t('toastCopiedAux', state.os, state.mode === 'restore'));
  });

  els.btnCopySkill.addEventListener('click', () => {
    copyText(skillInstallCommand(), t('toastCopiedSkill', state.os));
  });
}

async function init() {
  applyStaticLocale();
  bindEvents();
  try {
    const res = await fetch(DOSSIERS_URL, { cache: 'no-cache' });
    const data = await res.json();
    state.apps = data.apps || [];
    state.generatedAt = data.generatedAt || '';
    applyUrlParams();
    renderAll();
    syncLiveRules();
  } catch (err) {
    state.loadFailed = true;
    renderSyncStatus();
  }
}

init();
