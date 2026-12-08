const { invoke } = window.__TAURI__.core;

const I = {
  search: '<svg viewBox="0 0 16 16"><circle cx="6.5" cy="6.5" r="4.2"/><path d="M9.8 9.8 14 14"/></svg>',
  refresh: '<svg viewBox="0 0 16 16"><path d="M13 8a5 5 0 1 1-1.5-3.6M13 2.5v3h-3"/></svg>',
  trash: '<svg viewBox="0 0 16 16"><path d="M3 4.5h10M6.5 4.5V3h3v1.5M4.5 4.5l.6 8.5h5.8l.6-8.5M7 7v4M9 7v4"/></svg>',
  scan: '<svg viewBox="0 0 16 16"><path d="M2 5V3h2M12 3h2v2M14 11v2h-2M4 13H2v-2M2 8h12"/></svg>',
  back: '<svg viewBox="0 0 16 16"><path d="M13 8H3M7 4 3 8l4 4"/></svg>',
  all: '<svg viewBox="0 0 16 16"><rect x="2.5" y="2.5" width="11" height="11" rx="1.5"/><path d="m5 8.2 2.2 2.2L11 6"/></svg>',
  inv: '<svg viewBox="0 0 16 16"><rect x="2.5" y="2.5" width="11" height="11" rx="1.5"/><path d="M8 2.5v11"/></svg>',
  folder: '<svg viewBox="0 0 16 16"><path d="M1.8 4.5h4.2l1.4 1.5h6.8v6.8H1.8z"/></svg>',
  code: '<svg viewBox="0 0 16 16"><path d="M5 6 3 8l2 2M11 6l2 2-2 2M9 4 7 12"/></svg>',
  chk: '<svg viewBox="0 0 16 16"><path d="m3 8.5 3.2 3L13 4.5"/></svg>',
  dash: '<svg viewBox="0 0 16 16"><path d="M4 8h8"/></svg>',
  x: '<svg viewBox="0 0 16 16"><path d="m4 4 8 8M12 4l-8 8"/></svg>',
  lock: '<svg viewBox="0 0 16 16"><rect x="3.5" y="7" width="9" height="6.5" rx="1"/><path d="M5.5 7V5a2.5 2.5 0 0 1 5 0v2"/></svg>',
  up: '<svg class="arr" viewBox="0 0 8 6"><path d="M1 5l3-3.5L7 5"/></svg>',
  dn: '<svg class="arr" viewBox="0 0 8 6"><path d="M1 1l3 3.5L7 1"/></svg>',
};

document.querySelectorAll('[data-ico]').forEach((el) => {
  el.innerHTML = I[el.dataset.ico] || '';
});

const $ = (id) => document.getElementById(id);
const state = {
  apps: [],
  query: '',
  sortKey: 'date',
  sortAsc: false,
  selectedId: null,
  listFocused: true,
  scan: null,
  checks: new Set(),
  resFocus: -1,
  lastCleanRequest: null,
  scanApp: null,
  backupDir: '',
};

/* ---------- 格式化 ---------- */
function fmtSize(bytes) {
  if (!bytes) return '—';
  const kb = bytes / 1024;
  if (kb < 1) return `${bytes} B`;
  if (kb < 1024) return `${kb < 10 ? kb.toFixed(2) : kb < 100 ? kb.toFixed(1) : Math.round(kb)} KB`;
  const mb = kb / 1024;
  if (mb < 1024) return `${mb < 10 ? mb.toFixed(2) : mb < 100 ? mb.toFixed(1) : Math.round(mb)} MB`;
  const gb = mb / 1024;
  return `${gb < 10 ? gb.toFixed(2) : gb.toFixed(1)} GB`;
}

function fmtCount(n) {
  return n.toLocaleString('en-US');
}

function barRatio(bytes) {
  const mb = bytes / 1048576;
  if (mb <= 0) return 0;
  return Math.max(0.08, Math.min(1, (Math.log10(mb) + 1.2) / 4.6)).toFixed(2);
}

function esc(s) {
  return String(s ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
}

const TILE_COLORS = ['#1F7AD0', '#C8683F', '#6B5BA8', '#2F6FE0', '#2E7D5B', '#D9942B', '#C23B3B', '#E0592A', '#5C8A1E', '#7AA32E', '#3A6EA5', '#2AAE67', '#4A90C2'];

function tileFor(name) {
  const clean = name.replace(/[^\p{L}\p{N}]/gu, '');
  const isCjk = /[\u4e00-\u9fff]/.test(clean);
  const label = isCjk ? clean.slice(0, 1) : clean.slice(0, 2).toUpperCase();
  let hash = 0;
  for (const ch of name) hash = (hash * 31 + ch.codePointAt(0)) >>> 0;
  return { label, color: TILE_COLORS[hash % TILE_COLORS.length] };
}

/* ---------- 列表视图 ---------- */
function visibleApps() {
  const q = state.query.trim().toLowerCase();
  let rows = state.apps;
  if (q) {
    rows = rows.filter((a) => a.name.toLowerCase().includes(q) || a.publisher.toLowerCase().includes(q));
  }
  const dir = state.sortAsc ? 1 : -1;
  const key = state.sortKey;
  return [...rows].sort((a, b) => {
    let va;
    let vb;
    if (key === 'size') {
      va = a.sizeKb;
      vb = b.sizeKb;
    } else if (key === 'date') {
      va = a.installDate || '';
      vb = b.installDate || '';
    } else if (key === 'publisher') {
      va = a.publisher.toLowerCase();
      vb = b.publisher.toLowerCase();
    } else {
      va = a.name.toLowerCase();
      vb = b.name.toLowerCase();
    }
    if (va < vb) return -1 * dir;
    if (va > vb) return 1 * dir;
    return a.name.localeCompare(b.name);
  });
}

function renderHead() {
  document.querySelectorAll('#list-head > div').forEach((el) => {
    const key = el.dataset.sort;
    el.classList.toggle('sorted', key === state.sortKey);
    el.querySelector('.arr')?.remove();
    if (key === state.sortKey) el.insertAdjacentHTML('beforeend', state.sortAsc ? I.up : I.dn);
  });
}

function renderList() {
  const rows = visibleApps();
  renderHead();
  const html = rows
    .map((a) => {
      const sel = a.id === state.selectedId;
      const tile = tileFor(a.name);
      const bytes = a.sizeKb * 1024;
      return `<div class="tr${sel ? ' sel' : ''}${sel && state.listFocused ? ' focus' : ''}" data-id="${esc(a.id)}" style="--p:${barRatio(bytes)}">
        <div class="c1"><span class="ico" style="background:${tile.color}">${esc(tile.label)}</span><span class="ell" title="${esc(a.name)}">${esc(a.name)}</span>${a.aiProfile ? '<span class="ai">AI</span>' : ''}</div>
        <div class="c2 m">${esc(a.publisher || '—')}</div>
        <div class="c3">${fmtSize(bytes)}</div>
        <div class="c4 m">${esc(a.installDate || '—')}</div>
      </div>`;
    })
    .join('');
  $('list-rows').innerHTML = html || '<div class="empty">没有匹配的程序</div>';
  const sel = state.apps.find((a) => a.id === state.selectedId);
  $('st-count').textContent = `共 ${fmtCount(state.apps.length)} 个程序${state.query ? ` · 筛选出 ${rows.length} 个` : ''}`;
  $('st-sel').textContent = sel ? `已选 1 项 · ${fmtSize(sel.sizeKb * 1024)}` : '';
  renderPane(sel);
  if (sel) {
    const row = $('list-rows').querySelector('.tr.sel');
    row?.scrollIntoView({ block: 'nearest' });
  }
}

function renderPane(app) {
  if (!app) {
    $('pane').innerHTML = '<div class="hint">选择一个程序查看详情。</div>';
    return;
  }
  const tile = tileFor(app.name);
  const backup = app.aiProfile ? '卸载前可备份会话和配置' : '该程序不在 AI 备份支持范围内';
  $('pane').innerHTML = `
    <div class="big"><span class="ico" style="background:${tile.color}">${esc(tile.label)}</span></div>
    <div style="flex:1;min-width:0">
      <h3>${esc(app.name)}${app.aiProfile ? '<span class="ai">受支持的 AI 应用</span>' : ''}</h3>
      <dl class="props">
        <dt>版本</dt><dd>${esc(app.version || '—')}</dd>
        <dt>安装位置</dt><dd class="mono" title="${esc(app.installLocation)}">${esc(app.installLocation || '—')}</dd>
        <dt>安装类型</dt><dd>${esc(app.installType)}</dd>
        <dt>备份</dt><dd>${backup}</dd>
        <dt>大小</dt><dd>${fmtSize(app.sizeKb * 1024)}</dd>
        <dt>发布者</dt><dd>${esc(app.publisher || '—')}</dd>
      </dl>
    </div>
    <div class="act"><button class="btn primary lg def" id="pane-uninstall">卸载…</button></div>`;
  $('pane-uninstall').addEventListener('click', askUninstall);
}

/* ---------- 残留视图 ---------- */
function renderResidue() {
  const scan = state.scan;
  if (!scan) return;
  const ai = scan.items.filter((i) => i.group === 'ai');
  const desktop = scan.items.filter((i) => i.group !== 'ai');
  $('res-app').textContent = scan.appName;
  $('res-count').textContent = `卸载后残留 · ${scan.items.length} 项`;
  $('cmd-dir').textContent = `${scan.backupDir}\\`;
  $('cmd-zip').textContent = scan.zipName;

  const row = (item, index) => {
    if (!item.selectable) {
      return `<div class="rr ro" style="--p:${barRatio(item.size)}">
        <div class="cb"><div class="box dis">${I.lock}</div></div>
        <div class="path" title="${esc(item.path)}"><span class="ph">${esc(item.dirPart)}</span><span class="pt">${esc(item.namePart)}</span></div>
        <div class="o">${esc(item.owner)}</div>
        <div class="s">${item.kind === 'reg' ? '—' : fmtSize(item.size)}</div>
        <div class="b"><span class="pill r">仅查看</span></div>
      </div>`;
    }
    const on = state.checks.has(item.path);
    const fk = index === state.resFocus;
    return `<div class="rr${on ? ' sel' : ''}${fk ? ' fk' : ''}" data-path="${esc(item.path)}" data-index="${index}" style="--p:${barRatio(item.size)}">
      <div class="cb"><div class="box${on ? ' on' : ''}">${on ? I.chk : ''}</div></div>
      <div class="path" title="${esc(item.path)}"><span class="ph">${esc(item.dirPart)}</span><span class="pt">${esc(item.namePart)}</span></div>
      <div class="o">${esc(item.owner)}</div>
      <div class="s">${item.kind === 'reg' ? '—' : fmtSize(item.size)}</div>
      <div class="b"><span class="pill${on ? '' : ' n'}">${on ? '待备份' : '不备份'}</span></div>
    </div>`;
  };

  let html = '';
  if (ai.length) {
    const selected = ai.filter((i) => state.checks.has(i.path)).length;
    html += `<div class="grp">AI 应用数据 <span class="cnt">${ai.length}</span><small>可备份并清理 · 已选 ${selected} 项</small></div>`;
    ai.forEach((item) => {
      html += row(item, scan.items.indexOf(item));
    });
  }
  if (desktop.length) {
    html += `<div class="grp rg">桌面软件残留 <span class="cnt">${desktop.length}</span><small>仅供查看，AI Cleaner 不会修改</small></div>`;
    desktop.forEach((item) => {
      html += row(item, -1);
    });
  }
  if (!scan.items.length) {
    html = '<div class="empty">没有发现残留文件。</div>';
  }
  $('res-rows').innerHTML = html;

  const selectedItems = scan.items.filter((i) => i.selectable && state.checks.has(i.path));
  const bytes = selectedItems.reduce((sum, i) => sum + i.size, 0);
  $('cmd-sum').textContent = `已选 ${selectedItems.length} 项`;
  $('cmd-sum-sub').textContent = `${fmtSize(bytes)} · 将先备份这 ${selectedItems.length} 项；只读残留不会被修改`;
  const btn = $('btn-clean');
  btn.textContent = `备份并清理 ${selectedItems.length} 项`;
  btn.disabled = selectedItems.length === 0;
  $('res-st-count').textContent = `${scan.items.length} 项残留`;
  $('res-st-sel').textContent = `已选 ${selectedItems.length} 项 · ${fmtSize(bytes)}`;

  const headBox = $('res-head-box');
  const selectable = scan.items.filter((i) => i.selectable);
  headBox.className = 'box' + (selectedItems.length && selectedItems.length === selectable.length ? ' on' : '');
  headBox.innerHTML = selectedItems.length === 0 ? '' : selectedItems.length === selectable.length ? I.chk : I.dash;
}

/* ---------- 对话框 ---------- */
function showDialog(id) {
  $('scrim').hidden = false;
  document.querySelectorAll('.dlg').forEach((d) => (d.hidden = d.id !== id));
}

function closeDialogs() {
  $('scrim').hidden = true;
  document.querySelectorAll('.dlg').forEach((d) => (d.hidden = true));
}

document.querySelectorAll('[data-close]').forEach((el) => el.addEventListener('click', closeDialogs));

function confirmDialog({ title, text, detail, okLabel, onOk }) {
  $('confirm-title').textContent = title;
  $('confirm-text').textContent = text;
  const d = $('confirm-detail');
  d.hidden = !detail;
  d.textContent = detail || '';
  $('confirm-ok').textContent = okLabel;
  const btn = $('confirm-ok');
  btn.onclick = () => {
    closeDialogs();
    onOk();
  };
  showDialog('dlg-confirm');
}

function busy(title, text) {
  $('busy-title').textContent = title;
  $('busy-text').textContent = text || '';
  showDialog('dlg-busy');
}

/* ---------- 动作 ---------- */
async function refresh() {
  state.apps = await invoke('list_apps');
  if (!state.apps.some((a) => a.id === state.selectedId)) state.selectedId = null;
  renderList();
}

function askUninstall() {
  const app = state.apps.find((a) => a.id === state.selectedId);
  if (!app) return;
  confirmDialog({
    title: `卸载 ${app.name}？`,
    text: app.aiProfile
      ? '将启动该程序自带的卸载程序。卸载完成后 AI Cleaner 会扫描残留，并在清理前备份会话和配置。'
      : '将启动该程序自带的卸载程序。卸载完成后 AI Cleaner 会扫描残留。',
    detail: app.uninstallString || app.quietUninstallString || '该程序没有提供卸载命令。',
    okLabel: '启动卸载',
    onOk: async () => {
      busy('正在卸载…', `${app.name} 的卸载程序正在运行，请完成其中的步骤。`);
      try {
        await invoke('run_uninstall', { appId: app.id });
      } catch (e) {
        closeDialogs();
        confirmDialog({
          title: '卸载程序未能启动',
          text: String(e),
          okLabel: '仍然扫描残留',
          onOk: () => startScan(app),
        });
        return;
      }
      await startScan(app);
    },
  });
}

async function startScan(app) {
  busy('正在扫描残留…', '正在检查文件目录、快捷方式和注册表。');
  try {
    const scan = await invoke('scan_leftovers', { app: { id: app.id, name: app.name, publisher: app.publisher } });
    state.scan = scan;
    state.scanApp = app;
    state.checks = new Set(scan.items.filter((i) => i.selectable && i.defaultSelected).map((i) => i.path));
    state.resFocus = -1;
    closeDialogs();
    $('view-list').hidden = true;
    $('view-residue').hidden = false;
    renderResidue();
  } catch (e) {
    closeDialogs();
    confirmDialog({ title: '扫描失败', text: String(e), okLabel: '重试', onOk: () => startScan(app) });
  }
}

function backToList() {
  $('view-residue').hidden = true;
  $('view-list').hidden = false;
  state.scan = null;
  refresh();
}

async function runClean() {
  const scan = state.scan;
  if (!scan) return;
  const items = scan.items.filter((i) => i.selectable && state.checks.has(i.path));
  if (!items.length) return;
  const request = {
    appName: scan.appName,
    zipName: scan.zipName,
    items: items.map((i) => ({ kind: i.kind, path: i.path })),
    readOnlyCount: scan.items.filter((i) => !i.selectable).length,
    unselectedCount: scan.items.filter((i) => i.selectable && !state.checks.has(i.path)).length,
  };
  state.lastCleanRequest = request;
  busy('正在备份并校验…', `正在把 ${items.length} 项写入 ZIP 并逐条校验 CRC，完成后才会清理。`);
  const res = await invoke('backup_and_clean', { request });
  closeDialogs();
  if (res.ok) showDone(res, scan.appName);
  else showFail(res, scan.appName);
}

function showDone(res, appName) {
  $('done-text').textContent = `${appName} 的会话和配置已保存在 ZIP 中，可随时恢复。`;
  $('done-kv').innerHTML = `
    <div><dt>已清理文件</dt><dd class="n">${fmtCount(res.cleanedFiles)}<small>个文件（${res.cleanedItems} 个所选项目）</small></dd></div>
    <div><dt>释放空间</dt><dd class="n">${fmtSize(res.freedBytes)}</dd></div>
    <div><dt>备份文件</dt><dd><div class="zip"><span class="zi">ZIP</span><span class="mono" style="font-weight:600">${esc(res.zipName)}</span><span class="m">${fmtSize(res.zipSize)}</span><span class="vf">✓ 校验通过 · ${fmtCount(res.zipEntries)} 个条目</span></div></dd></div>
    <div><dt>保存位置</dt><dd class="mono" style="overflow:hidden;text-overflow:ellipsis;white-space:nowrap" title="${esc(res.backupDir)}">${esc(res.backupDir)}</dd></div>
    <div><dt>未处理</dt><dd class="m">${res.readOnlyCount} 项桌面软件残留（只读）· ${res.unselectedCount} 项未勾选</dd></div>`;
  $('done-open').onclick = () => invoke('open_path', { path: res.backupDir });
  showDialog('dlg-done');
}

function showFail(res, appName) {
  const f = res.failure;
  $('fail-title').textContent = f.message;
  $('fail-text').textContent = `未清理任何文件，${appName} 的会话和配置仍在原位置。`;
  $('fail-detail').innerHTML = `<b style="color:var(--text)">原因：</b>${esc(f.detail)}<br><span class="mono">${esc(f.zipKept)} 已保留以便排查</span>`;
  $('fail-next').innerHTML = f.nextSteps.map((s) => `<li>${esc(s)}</li>`).join('');
  $('fail-retry').onclick = () => {
    closeDialogs();
    runClean();
  };
  $('fail-open').onclick = () => invoke('open_path', { path: res.backupDir });
  showDialog('dlg-fail');
}

/* ---------- 事件 ---------- */
$('list-rows').addEventListener('click', (e) => {
  const row = e.target.closest('.tr');
  if (!row) return;
  state.selectedId = row.dataset.id;
  state.listFocused = true;
  renderList();
});

$('list-rows').addEventListener('dblclick', (e) => {
  if (e.target.closest('.tr')) askUninstall();
});

$('list-head').addEventListener('click', (e) => {
  const head = e.target.closest('[data-sort]');
  if (!head) return;
  const key = head.dataset.sort;
  if (state.sortKey === key) state.sortAsc = !state.sortAsc;
  else {
    state.sortKey = key;
    state.sortAsc = key === 'name' || key === 'publisher';
  }
  renderList();
});

$('search').addEventListener('input', (e) => {
  state.query = e.target.value;
  renderList();
});

$('btn-refresh').addEventListener('click', refresh);
$('btn-uninstall').addEventListener('click', askUninstall);
$('btn-scan').addEventListener('click', () => {
  const app = state.apps.find((a) => a.id === state.selectedId);
  if (app) startScan(app);
});
$('btn-backups').addEventListener('click', () => invoke('open_path', { path: state.backupDir }));

$('btn-rescan').addEventListener('click', () => {
  if (state.scanApp) startScan(state.scanApp);
});
$('btn-back').addEventListener('click', backToList);
$('btn-cancel').addEventListener('click', backToList);
$('btn-clean').addEventListener('click', runClean);
$('btn-all').addEventListener('click', () => {
  state.scan.items.filter((i) => i.selectable).forEach((i) => state.checks.add(i.path));
  renderResidue();
});
$('btn-invert').addEventListener('click', () => {
  state.scan.items
    .filter((i) => i.selectable)
    .forEach((i) => {
      if (state.checks.has(i.path)) state.checks.delete(i.path);
      else state.checks.add(i.path);
    });
  renderResidue();
});
$('res-head-box').addEventListener('click', () => $('btn-all').click());

$('res-rows').addEventListener('click', (e) => {
  const row = e.target.closest('.rr[data-path]');
  if (!row) return;
  const path = row.dataset.path;
  state.resFocus = Number(row.dataset.index);
  if (state.checks.has(path)) state.checks.delete(path);
  else state.checks.add(path);
  renderResidue();
});

document.addEventListener('keydown', (e) => {
  if (!$('scrim').hidden) {
    if (e.key === 'Escape' && $('dlg-busy').hidden) closeDialogs();
    return;
  }
  const inResidue = !$('view-residue').hidden;
  if (e.ctrlKey && e.key.toLowerCase() === 'f') {
    e.preventDefault();
    if (inResidue) return;
    $('search').focus();
    $('search').select();
    return;
  }
  if (e.key === 'F5') {
    e.preventDefault();
    if (!inResidue) refresh();
    return;
  }
  if (inResidue) {
    const selectable = state.scan.items.map((i, idx) => ({ i, idx })).filter((x) => x.i.selectable);
    if (e.key === 'Escape') {
      backToList();
      return;
    }
    if (e.ctrlKey && e.key.toLowerCase() === 'a') {
      e.preventDefault();
      $('btn-all').click();
      return;
    }
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      if (!selectable.length) return;
      const cur = selectable.findIndex((x) => x.idx === state.resFocus);
      const next = e.key === 'ArrowDown' ? Math.min(selectable.length - 1, cur + 1) : Math.max(0, cur - 1);
      state.resFocus = selectable[cur === -1 ? 0 : next].idx;
      renderResidue();
      return;
    }
    if (e.key === ' ') {
      e.preventDefault();
      const item = state.scan.items[state.resFocus];
      if (item && item.selectable) {
        if (state.checks.has(item.path)) state.checks.delete(item.path);
        else state.checks.add(item.path);
        renderResidue();
      }
      return;
    }
    return;
  }
  const rows = visibleApps();
  if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
    e.preventDefault();
    if (!rows.length) return;
    const cur = rows.findIndex((a) => a.id === state.selectedId);
    const next = e.key === 'ArrowDown' ? Math.min(rows.length - 1, cur + 1) : Math.max(0, cur - 1);
    state.selectedId = rows[cur === -1 ? 0 : next].id;
    state.listFocused = true;
    renderList();
    return;
  }
  if (e.key === 'Enter' && document.activeElement !== $('search')) {
    e.preventDefault();
    askUninstall();
  }
});

/* ---------- 菜单 ---------- */
const MENUS = {
  file: [
    { label: '刷新列表', hint: 'F5', run: refresh },
    { label: '打开备份目录', run: () => invoke('open_path', { path: state.backupDir }) },
  ],
  view: [
    { label: '按名称排序', run: () => setSort('name') },
    { label: '按发布者排序', run: () => setSort('publisher') },
    { label: '按大小排序', run: () => setSort('size') },
    { label: '按安装日期排序', run: () => setSort('date') },
  ],
  tools: [
    { label: '扫描所选程序残留', run: () => { const a = state.apps.find((x) => x.id === state.selectedId); if (a) startScan(a); } },
    { label: '启动卸载程序', run: askUninstall },
  ],
  help: [{ label: '关于 AI Cleaner', run: () => confirmDialog({ title: 'AI Cleaner 0.1.0', text: '便携卸载工具：清理受支持的 AI 应用残留前，先把会话和配置打包为 ZIP 并校验。', okLabel: '好的', onOk: () => {} }) }],
};

function setSort(key) {
  state.sortKey = key;
  state.sortAsc = key === 'name' || key === 'publisher';
  renderList();
}

let openMenu = null;
function closeMenu() {
  openMenu?.remove();
  openMenu = null;
}

document.querySelectorAll('.menubar > span[data-menu]').forEach((el) => {
  el.addEventListener('click', (e) => {
    e.stopPropagation();
    const items = MENUS[el.dataset.menu];
    if (!items) return;
    closeMenu();
    const menu = document.createElement('div');
    menu.className = 'menu';
    menu.innerHTML = items
      .map((it, i) => `<div data-i="${i}">${esc(it.label)}${it.hint ? `<span class="m">${esc(it.hint)}</span>` : ''}</div>`)
      .join('');
    menu.style.left = `${el.getBoundingClientRect().left}px`;
    document.body.appendChild(menu);
    menu.addEventListener('click', (ev) => {
      const item = ev.target.closest('[data-i]');
      if (!item) return;
      const it = items[Number(item.dataset.i)];
      closeMenu();
      it.run();
    });
    openMenu = menu;
  });
});

document.addEventListener('click', closeMenu);

const menuStyle = document.createElement('style');
menuStyle.textContent = `
.menu{position:fixed;top:30px;z-index:20;min-width:180px;background:var(--surface);border:1px solid var(--line-strong);border-radius:5px;box-shadow:0 8px 24px rgba(40,34,24,.28);padding:4px}
.menu>div{height:26px;display:flex;align-items:center;justify-content:space-between;gap:20px;padding:0 10px;border-radius:4px;cursor:default}
.menu>div:hover{background:var(--ink);color:#fff}
.menu>div:hover .m{color:#fff}
`;
document.head.appendChild(menuStyle);

/* ---------- 启动 ---------- */
(async function init() {
  state.backupDir = await invoke('backup_dir_path');
  await refresh();
})();
