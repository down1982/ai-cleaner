const BUNDLED_URL = './data/dossiers.json';
const LIVE_V2_URL = 'https://down1982.github.io/ai-cleaner-rules/v2/dossiers/latest.json';
const SKILL_URL = 'https://down1982.github.io/ai-cleaner/skill/SKILL.md';
const CURATED_IDS = ['orca', 'codex', 'claude', 'antigravity', 'cursor', 'openclaw'];

const HOME_I18N = {
  zh: {
    title: 'AI Cleaner — 给 AI 生态做减法',
    h1: '给 AI 生态做减法',
    placeholder: '输入或选择应用（如 Orca、Codex、Raycast）',
    inputAria: '目标应用',
    menuAria: '目标应用列表',
    modeGroupAria: '清理模式',
    go: '进入',
    modeFull: '彻底卸载',
    modeAudit: '仅扫描',
    modeBackup: '打包归档',
    modeRestore: '恢复',
    localSyncDefault: '本地档案',
    localPrefix: '本地',
    customPrefix: '自定义：',
    copySkill: '复制 Skill',
    desktop: '桌面端',
    dossiers: '档案 JSON',
    toastCopied: '已复制 Skill 安装命令',
    toastFailed: '复制失败，请手动查看 SKILL.md',
    themeToLightAria: '切换浅色主题',
    themeToDarkAria: '切换暗黑主题',
    langAria: 'Switch to English',
    langBtn: 'EN',
  },
  en: {
    title: 'AI Cleaner — Subtract from the AI ecosystem',
    h1: 'Subtract from the AI ecosystem',
    placeholder: 'Search or enter an app (e.g. Orca, Codex, Raycast)',
    inputAria: 'Target application',
    menuAria: 'Target applications list',
    modeGroupAria: 'Cleanup mode',
    go: 'Open',
    modeFull: 'Uninstall',
    modeAudit: 'Audit',
    modeBackup: 'Backup',
    modeRestore: 'Restore',
    localSyncDefault: 'Local dossiers',
    localPrefix: 'Local',
    customPrefix: 'Custom: ',
    copySkill: 'Copy Skill',
    desktop: 'Desktop App',
    dossiers: 'Dossiers JSON',
    toastCopied: 'Copied Skill install command',
    toastFailed: 'Copy failed, please open SKILL.md manually',
    themeToLightAria: 'Switch to light theme',
    themeToDarkAria: 'Switch to dark theme',
    langAria: '切换为中文',
    langBtn: '中文',
  },
};

const prefs = window.AICleanerPrefs;

const state = {
  apps: [],
  syncSource: 'default',
  os: detectOs(),
  mode: 'full',
  menuOpen: false,
  activeIndex: -1,
  entries: [],
};

const els = {
  input: document.getElementById('cmd-input'),
  go: document.getElementById('btn-go'),
  menu: document.getElementById('cmd-menu'),
  sync: document.getElementById('home-sync'),
  copySkill: document.getElementById('btn-copy-skill'),
  toast: document.getElementById('toast'),
  radios: Array.from(document.querySelectorAll('input[name="mode"]')),
  modeFieldset: document.querySelector('.mode-detents'),
  btnLang: document.getElementById('btn-lang'),
  btnTheme: document.getElementById('btn-theme'),
  i18nNodes: Array.from(document.querySelectorAll('[data-i18n]')),
};

let toastTimer = null;

function t(key) {
  const lang = prefs ? prefs.getLang() : 'zh';
  return (HOME_I18N[lang] && HOME_I18N[lang][key]) || HOME_I18N.zh[key] || '';
}

function detectOs() {
  const ua = (navigator.userAgent || '').toLowerCase();
  const platform = (navigator.platform || '').toLowerCase();
  return ua.includes('windows') || platform.includes('win') ? 'windows' : 'macos';
}

function renderSyncText() {
  if (!els.sync) return;
  if (state.syncSource === 'v2') {
    els.sync.textContent = `v2 · ${state.apps.length}`;
  } else if (state.syncSource === 'local') {
    els.sync.textContent = `${t('localPrefix')} · ${state.apps.length}`;
  } else {
    els.sync.textContent = t('localSyncDefault');
  }
}

function applyLocale() {
  document.title = t('title');
  els.i18nNodes.forEach((node) => {
    const key = node.dataset.i18n;
    if (key) node.textContent = t(key);
  });
  if (els.input) {
    els.input.placeholder = t('placeholder');
    els.input.setAttribute('aria-label', t('inputAria'));
  }
  if (els.menu) {
    els.menu.setAttribute('aria-label', t('menuAria'));
  }
  if (els.modeFieldset) {
    els.modeFieldset.setAttribute('aria-label', t('modeGroupAria'));
  }
  if (els.btnLang) {
    els.btnLang.textContent = t('langBtn');
    els.btnLang.setAttribute('aria-label', t('langAria'));
  }
  if (els.btnTheme && prefs) {
    const isDark = prefs.getTheme() === 'dark';
    els.btnTheme.setAttribute('aria-label', isDark ? t('themeToLightAria') : t('themeToDarkAria'));
  }
  renderSyncText();
  if (state.menuOpen) renderMenu();
}

function showToast(text) {
  if (!els.toast) return;
  els.toast.textContent = text;
  els.toast.hidden = false;
  window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => {
    els.toast.hidden = true;
  }, 2400);
}

async function copyText(text) {
  if (navigator.clipboard && window.isSecureContext) {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      // Fallback below
    }
  }
  const area = document.createElement('textarea');
  area.value = text;
  area.setAttribute('readonly', '');
  area.style.position = 'fixed';
  area.style.opacity = '0';
  document.body.appendChild(area);
  area.select();
  let ok = false;
  try {
    ok = document.execCommand('copy');
  } catch {
    ok = false;
  }
  document.body.removeChild(area);
  return ok;
}

function buildWorkbenchHref(appId, customName) {
  const params = new URLSearchParams();
  params.set('app', appId);
  params.set('os', state.os);
  params.set('mode', state.mode);
  if (appId === 'custom' && customName) {
    params.set('name', customName);
  }
  return `./workbench.html?${params.toString()}`;
}

function matchHaystack(app) {
  return [
    app.id,
    app.displayName,
    app.vendor,
    ...(app.bundleIds || []),
    ...(app.npm || []),
    ...(app.msix || []),
    ...(app.win32 || []),
  ]
    .filter(Boolean)
    .join(' ')
    .toLowerCase();
}

function computeEntries(rawQuery) {
  const query = rawQuery.trim();
  if (!query) {
    const curated = [];
    for (const id of CURATED_IDS) {
      const found = state.apps.find((a) => a.id === id);
      if (found) curated.push(found);
    }
    const list = curated.length > 0 ? curated : state.apps.slice(0, 6);
    return list.map((app) => ({
      type: 'app',
      id: app.id,
      title: app.displayName || app.id,
      meta: app.vendor || app.id,
      risk: app.riskLevel || 'medium',
      href: buildWorkbenchHref(app.id),
    }));
  }

  const q = query.toLowerCase();
  const matched = state.apps
    .filter((app) => matchHaystack(app).includes(q))
    .slice(0, 7)
    .map((app) => ({
      type: 'app',
      id: app.id,
      title: app.displayName || app.id,
      meta: app.vendor || app.id,
      risk: app.riskLevel || 'medium',
      href: buildWorkbenchHref(app.id),
    }));

  matched.push({
    type: 'custom',
    id: 'custom',
    title: `${t('customPrefix')}${query}`,
    meta: 'custom',
    risk: 'low',
    href: buildWorkbenchHref('custom', query),
  });

  return matched;
}

function renderMenu() {
  state.entries = computeEntries(els.input.value);
  if (state.activeIndex >= state.entries.length) {
    state.activeIndex = state.entries.length - 1;
  }

  els.menu.textContent = '';
  const frag = document.createDocumentFragment();

  state.entries.forEach((entry, index) => {
    const link = document.createElement('a');
    link.className = 'cmd-row' + (index === state.activeIndex ? ' is-active' : '');
    link.href = entry.href;
    link.setAttribute('role', 'option');
    link.setAttribute('aria-selected', index === state.activeIndex ? 'true' : 'false');

    const main = document.createElement('span');
    main.className = 'cmd-row-main';

    const dot = document.createElement('span');
    dot.className = 'risk-dot';
    dot.dataset.risk = entry.risk;
    dot.setAttribute('aria-hidden', 'true');

    const title = document.createElement('span');
    title.className = 'cmd-row-title';
    title.textContent = entry.title;

    const meta = document.createElement('span');
    meta.className = 'cmd-row-meta';
    meta.textContent = entry.meta;

    main.append(dot, title);
    link.append(main, meta);

    link.addEventListener('mouseenter', () => {
      setActiveIndex(index, false);
    });

    frag.appendChild(link);
  });

  els.menu.appendChild(frag);
}

function setActiveIndex(nextIndex, shouldScroll = true) {
  state.activeIndex = nextIndex;
  const rows = els.menu.querySelectorAll('.cmd-row');
  rows.forEach((row, idx) => {
    const active = idx === nextIndex;
    row.classList.toggle('is-active', active);
    row.setAttribute('aria-selected', active ? 'true' : 'false');
    if (active && shouldScroll) {
      row.scrollIntoView({ block: 'nearest' });
    }
  });
}

function openMenu() {
  renderMenu();
  state.menuOpen = true;
  els.menu.hidden = false;
  els.input.setAttribute('aria-expanded', 'true');
}

function closeMenu() {
  state.menuOpen = false;
  state.activeIndex = -1;
  els.menu.hidden = true;
  els.input.setAttribute('aria-expanded', 'false');
}

function resolveLaunchHref() {
  if (state.menuOpen && state.activeIndex >= 0 && state.entries[state.activeIndex]) {
    return state.entries[state.activeIndex].href;
  }

  const query = els.input.value.trim();
  if (!query) {
    const fallback = state.apps.some((a) => a.id === 'orca')
      ? 'orca'
      : (state.apps[0] && state.apps[0].id) || 'orca';
    return buildWorkbenchHref(fallback);
  }

  const q = query.toLowerCase();
  const exact = state.apps.find(
    (a) => a.id.toLowerCase() === q || (a.displayName || '').toLowerCase() === q
  );
  if (exact) {
    return buildWorkbenchHref(exact.id);
  }

  return buildWorkbenchHref('custom', query);
}

function launch() {
  window.location.href = resolveLaunchHref();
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

async function initDossiers() {
  try {
    const res = await fetch(BUNDLED_URL);
    if (res.ok) {
      const data = await res.json();
      state.apps = Array.isArray(data.apps) ? data.apps : [];
      state.syncSource = 'local';
      renderSyncText();
      if (state.menuOpen) renderMenu();
    }
  } catch {
    // Keep empty list until v2 fetch finishes
  }

  try {
    const res = await fetch(LIVE_V2_URL, { cache: 'no-store' });
    if (res.ok) {
      const data = await res.json();
      if (Array.isArray(data.apps) && data.apps.length > 0) {
        state.apps = mergeApps(state.apps, data.apps);
        state.syncSource = 'v2';
        renderSyncText();
        if (state.menuOpen) renderMenu();
      }
    }
  } catch {
    // Keep bundled state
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
    prefs.subscribe(applyLocale);
  }

  els.input.addEventListener('focus', () => {
    openMenu();
  });

  els.input.addEventListener('input', () => {
    state.activeIndex = -1;
    openMenu();
  });

  els.input.addEventListener('keydown', (event) => {
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      if (!state.menuOpen) openMenu();
      if (state.entries.length > 0) {
        const next = state.activeIndex < state.entries.length - 1 ? state.activeIndex + 1 : 0;
        setActiveIndex(next);
      }
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      if (!state.menuOpen) openMenu();
      if (state.entries.length > 0) {
        const prev = state.activeIndex > 0 ? state.activeIndex - 1 : state.entries.length - 1;
        setActiveIndex(prev);
      }
    } else if (event.key === 'Enter') {
      event.preventDefault();
      launch();
    } else if (event.key === 'Escape') {
      event.preventDefault();
      closeMenu();
    }
  });

  els.go.addEventListener('click', launch);

  els.radios.forEach((radio) => {
    radio.addEventListener('change', () => {
      if (radio.checked) {
        state.mode = radio.value;
        if (state.menuOpen) renderMenu();
      }
    });
  });

  document.addEventListener('click', (event) => {
    if (!event.target.closest('.command-shell')) {
      closeMenu();
    }
  });

  document.addEventListener('keydown', (event) => {
    if (
      event.key === '/' &&
      !event.metaKey &&
      !event.ctrlKey &&
      !event.altKey &&
      document.activeElement !== els.input
    ) {
      const tag = (document.activeElement && document.activeElement.tagName) || '';
      if (tag !== 'INPUT' && tag !== 'TEXTAREA') {
        event.preventDefault();
        els.input.focus();
      }
    }
  });

  els.copySkill.addEventListener('click', async () => {
    const cmd =
      state.os === 'windows'
        ? `mkdir -Force "$HOME\\.agents\\skills\\ai-cleaner" | Out-Null; irm "${SKILL_URL}" -OutFile "$HOME\\.agents\\skills\\ai-cleaner\\SKILL.md"`
        : `mkdir -p ~/.agents/skills/ai-cleaner && curl -fsSL ${SKILL_URL} -o ~/.agents/skills/ai-cleaner/SKILL.md`;
    const ok = await copyText(cmd);
    showToast(ok ? t('toastCopied') : t('toastFailed'));
  });
}

applyLocale();
bindEvents();
initDossiers();
