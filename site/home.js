const BUNDLED_URL = './data/dossiers.json';
const LIVE_V2_URL = 'https://down1982.github.io/ai-cleaner-rules/v2/dossiers/latest.json';
const SKILL_URL = 'https://down1982.github.io/ai-cleaner/skill/SKILL.md';
const CURATED_IDS = ['orca', 'codex', 'claude', 'antigravity', 'cursor', 'openclaw'];

const state = {
  apps: [],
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
};

let toastTimer = null;

function detectOs() {
  const ua = (navigator.userAgent || '').toLowerCase();
  const platform = (navigator.platform || '').toLowerCase();
  return ua.includes('windows') || platform.includes('win') ? 'windows' : 'macos';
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
    title: `自定义：${query}`,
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
      if (els.sync) {
        els.sync.textContent = `本地 · ${state.apps.length}`;
      }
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
        if (els.sync) {
          els.sync.textContent = `v2 · ${state.apps.length}`;
        }
        if (state.menuOpen) renderMenu();
      }
    }
  } catch {
    // Keep bundled state
  }
}

function bindEvents() {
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
    showToast(ok ? '已复制 Skill 安装命令' : '复制失败，请手动查看 SKILL.md');
  });
}

bindEvents();
initDossiers();
