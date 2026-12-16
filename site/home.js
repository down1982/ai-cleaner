const DOSSIERS_URL = './data/dossiers.json';
const V2_DOSSIERS_URL = 'https://down1982.github.io/ai-cleaner-rules/v2/dossiers/latest.json';
const SITE_BASE = 'https://down1982.github.io/ai-cleaner/';

const state = {
  apps: [],
  os: (navigator.userAgent || '').toLowerCase().includes('windows') ? 'windows' : 'macos',
};

const els = {
  syncPill: document.getElementById('home-sync'),
  syncText: document.getElementById('home-sync-text'),
  heroApp: document.getElementById('hero-app'),
  heroMode: document.getElementById('hero-mode'),
  btnGo: document.getElementById('btn-go-workbench'),
  btnSkill: document.getElementById('btn-copy-skill'),
  toast: document.getElementById('toast'),
};

const esc = (s) =>
  String(s)
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;');

function showToast(msg) {
  els.toast.textContent = msg;
  els.toast.hidden = false;
  clearTimeout(showToast._t);
  showToast._t = setTimeout(() => {
    els.toast.hidden = true;
  }, 2200);
}

async function copyText(text, msg) {
  try {
    if (navigator.clipboard && window.isSecureContext) {
      await navigator.clipboard.writeText(text);
    } else {
      throw new Error('no clipboard');
    }
  } catch {
    const a = document.createElement('textarea');
    a.value = text;
    a.setAttribute('readonly', '');
    a.style.position = 'fixed';
    a.style.left = '-9999px';
    document.body.appendChild(a);
    a.select();
    document.execCommand('copy');
    document.body.removeChild(a);
  }
  showToast(msg);
}

function renderSelect() {
  const buckets = [
    { label: '高侵入', items: state.apps.filter((a) => a.riskLevel === 'high') },
    { label: '桌面 & IDE', items: state.apps.filter((a) => a.riskLevel !== 'high' && (a.category === 'agent-desktop' || a.category === 'ide')) },
    { label: 'CLI & 工具', items: state.apps.filter((a) => a.riskLevel !== 'high' && a.category !== 'agent-desktop' && a.category !== 'ide') },
  ];
  const opts = buckets
    .filter((b) => b.items.length > 0)
    .map(
      (b) =>
        `<optgroup label="${esc(b.label)}">${b.items
          .map((a) => `<option value="${esc(a.id)}">${esc(a.displayName)} · ${esc(a.vendor)}</option>`)
          .join('')}</optgroup>`,
    )
    .join('');

  els.heroApp.innerHTML = `${opts}<optgroup label="自定义"><option value="custom">+ 自定义应用…</option></optgroup>`;
  if (state.apps.some((a) => a.id === 'orca')) {
    els.heroApp.value = 'orca';
  }
}

async function init() {
  els.btnGo.addEventListener('click', () => {
    const app = els.heroApp.value || 'orca';
    const mode = els.heroMode.value || 'full';
    window.location.href = `./workbench.html?app=${encodeURIComponent(app)}&os=${state.os}&mode=${encodeURIComponent(mode)}`;
  });

  els.btnSkill.addEventListener('click', () => {
    const cmd =
      state.os === 'windows'
        ? `New-Item -ItemType Directory -Force "$env:USERPROFILE\\.agents\\skills\\ai-cleaner" | Out-Null; Invoke-WebRequest -Uri "${SITE_BASE}skill/SKILL.md" -OutFile "$env:USERPROFILE\\.agents\\skills\\ai-cleaner\\SKILL.md"`
        : `mkdir -p ~/.agents/skills/ai-cleaner && curl -fsSL ${SITE_BASE}skill/SKILL.md -o ~/.agents/skills/ai-cleaner/SKILL.md`;
    copyText(cmd, `已复制 ${state.os} Skill 安装命令`);
  });

  try {
    const local = await fetch(DOSSIERS_URL, { cache: 'no-cache' }).then((r) => r.json());
    state.apps = local.apps || [];
    renderSelect();
    els.syncText.textContent = `内置 · ${state.apps.length}`;

    const v2 = await fetch(V2_DOSSIERS_URL, { cache: 'no-store' }).then((r) => (r.ok ? r.json() : null));
    if (v2?.apps?.length) {
      state.apps = v2.apps;
      renderSelect();
      els.syncPill.className = 'sync-pill ok';
      els.syncText.textContent = `v2 · ${state.apps.length}`;
    }
  } catch {
    els.syncText.textContent = '离线';
  }
}

init();
