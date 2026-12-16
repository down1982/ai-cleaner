const DOSSIERS_URL = './data/dossiers.json';
const V2_DOSSIERS_URL = 'https://down1982.github.io/ai-cleaner-rules/v2/dossiers/latest.json';
const LIVE_MANIFEST_URL = 'https://down1982.github.io/ai-cleaner-rules/v1/rules/windows/stable/manifest.json';
const SITE_BASE = 'https://down1982.github.io/ai-cleaner/';

const FEATURED_IDS = ['orca', 'codex', 'claude', 'antigravity', 'cursor', 'openclaw'];

const state = {
  apps: [],
  os: detectDefaultOs(),
  v2Count: 0,
  rev: null,
};

const els = {
  syncPill: document.getElementById('home-sync'),
  syncText: document.getElementById('home-sync-text'),
  heroApp: document.getElementById('hero-app'),
  heroMode: document.getElementById('hero-mode'),
  btnGoWorkbench: document.getElementById('btn-go-workbench'),
  btnCopySkillHero: document.getElementById('btn-copy-skill-hero'),
  btnCopySkillCard: document.getElementById('btn-copy-skill-card'),
  homeSkillCmd: document.getElementById('home-skill-cmd'),
  featuredGrid: document.getElementById('featured-grid'),
  featuredNote: document.getElementById('featured-note'),
  allAppsLink: document.getElementById('all-apps-link'),
  toast: document.getElementById('toast'),
};

function detectDefaultOs() {
  const ua = (navigator.userAgent || '').toLowerCase();
  return ua.includes('windows') ? 'windows' : 'macos';
}

function escapeHtml(str) {
  return String(str)
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;');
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

function skillInstallCommand() {
  if (state.os === 'windows') {
    return `New-Item -ItemType Directory -Force "$env:USERPROFILE\\.agents\\skills\\ai-cleaner" | Out-Null\nInvoke-WebRequest -Uri "${SITE_BASE}skill/SKILL.md" -OutFile "$env:USERPROFILE\\.agents\\skills\\ai-cleaner\\SKILL.md"`;
  }
  return `mkdir -p ~/.agents/skills/ai-cleaner && \\\n  curl -fsSL ${SITE_BASE}skill/SKILL.md -o ~/.agents/skills/ai-cleaner/SKILL.md`;
}

function renderLaunchSelect() {
  const buckets = [
    { label: '高侵入 · 跨 Agent 注入', items: state.apps.filter((a) => a.riskLevel === 'high') },
    { label: '桌面端与 IDE', items: state.apps.filter((a) => a.riskLevel !== 'high' && (a.category === 'agent-desktop' || a.category === 'ide')) },
    { label: 'CLI 与辅助工具', items: state.apps.filter((a) => a.riskLevel !== 'high' && a.category !== 'agent-desktop' && a.category !== 'ide') },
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

  els.heroApp.innerHTML = `${html}<optgroup label="自定义"><option value="custom">+ 自定义任意应用…</option></optgroup>`;
  if (state.apps.some((a) => a.id === 'orca')) {
    els.heroApp.value = 'orca';
  }
}

function renderFeaturedGrid() {
  const byId = new Map(state.apps.map((a) => [a.id, a]));
  const featured = FEATURED_IDS.map((id) => byId.get(id)).filter(Boolean);

  els.featuredGrid.innerHTML = featured
    .map((app) => {
      const href = `./workbench.html?app=${encodeURIComponent(app.id)}&os=${state.os}&mode=full`;
      const highBadge = app.riskLevel === 'high' ? '<span class="risk-tag">高侵入</span>' : '';
      const injCount = (app.macos?.injectedComponents?.length || 0) + (app.windows?.injectedComponents?.length || 0);
      const hint = injCount > 0 ? '含跨 Agent 修补档案' : '含会话与保护红线';
      return `
        <a class="dossier-card" href="${href}">
          <div>
            <div class="card-top">
              <div class="card-title-group">
                <span class="card-name">${escapeHtml(app.displayName)}</span>
                <span class="card-vendor">${escapeHtml(app.vendor)}</span>
              </div>
              ${highBadge}
            </div>
            <p class="card-desc">${escapeHtml(app.summary)}</p>
          </div>
          <div class="card-foot">
            <span class="card-foot-hint">${escapeHtml(hint)}</span>
            <span>打开档案 →</span>
          </div>
        </a>
      `;
    })
    .join('');

  els.allAppsLink.textContent = `查看全部 ${state.apps.length} 款 →`;
}

async function syncLive() {
  const [v2Res, v1Res] = await Promise.allSettled([
    fetch(V2_DOSSIERS_URL, { cache: 'no-store' }).then((r) => (r.ok ? r.json() : Promise.reject(r.status))),
    fetch(LIVE_MANIFEST_URL, { cache: 'no-store' }).then((r) => (r.ok ? r.json() : Promise.reject(r.status))),
  ]);

  if (v2Res.status === 'fulfilled' && Array.isArray(v2Res.value.apps) && v2Res.value.apps.length > 0) {
    state.apps = v2Res.value.apps;
    state.v2Count = state.apps.length;
    renderLaunchSelect();
    renderFeaturedGrid();
  }

  if (v1Res.status === 'fulfilled' && v1Res.value?.signed) {
    try {
      const signed = JSON.parse(v1Res.value.signed);
      state.rev = signed.revision || null;
    } catch {
      state.rev = null;
    }
  }

  if (state.v2Count || state.rev) {
    els.syncPill.className = 'sync-pill ok';
    const parts = [];
    if (state.v2Count) parts.push(`v2 (${state.v2Count})`);
    if (state.rev) parts.push(`Rev ${state.rev}`);
    els.syncText.textContent = parts.join(' · ');
    els.featuredNote.textContent = `已实时融合 ${state.v2Count || state.apps.length} 款统一档案`;
  } else {
    els.syncPill.className = 'sync-pill fallback';
    els.syncText.textContent = `内置 (${state.apps.length})`;
  }
}

function bindEvents() {
  els.btnGoWorkbench.addEventListener('click', () => {
    const app = els.heroApp.value || 'orca';
    const mode = els.heroMode.value || 'full';
    window.location.href = `./workbench.html?app=${encodeURIComponent(app)}&os=${state.os}&mode=${encodeURIComponent(mode)}`;
  });

  const handleCopySkill = () => {
    copyText(skillInstallCommand().replace(' \\\n  ', ' '), `已复制 ${state.os} Agent Skill 安装命令`);
  };
  els.btnCopySkillHero.addEventListener('click', handleCopySkill);
  els.btnCopySkillCard.addEventListener('click', handleCopySkill);
}

async function init() {
  els.homeSkillCmd.textContent = skillInstallCommand();
  bindEvents();

  try {
    const res = await fetch(DOSSIERS_URL, { cache: 'no-cache' });
    const data = await res.json();
    state.apps = data.apps || [];
    renderLaunchSelect();
    renderFeaturedGrid();
    syncLive();
  } catch (err) {
    els.syncPill.className = 'sync-pill fallback';
    els.syncText.textContent = '加载失败';
  }
}

init();
