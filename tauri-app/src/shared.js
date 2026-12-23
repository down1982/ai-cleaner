'use strict';

const $ = (selector, root = document) => root.querySelector(selector);
const $$ = (selector, root = document) => [...root.querySelectorAll(selector)];
const { invoke } = window.__TAURI__.core;
const ui = {
  view: 'list', apps: [], visible: [], selected: null, filter: 'all', sort: 'name', descending: false,
  partial: [], loading: false, error: '', settingsError: '', config: null, version: '', rules: null,
  icons: new Map(), preview: null, refreshOnReturn: false, rulesChanged: false, busy: false
};
const popup = $('#dialog');
const busyBox = $('#busy');
const number = new Intl.NumberFormat('zh-CN');
const iconPaths = {
  remove:'M4 6.5H20M9 6V3.5H15V6M6 7L7 20H17L18 7M10 10V17M14 10V17',
  search:'M16.5 10A6.5 6.5 0 1 1 3.5 10A6.5 6.5 0 1 1 16.5 10ZM15 15L20.5 20.5',
  refresh:'M20 4V10H14M20 10A8.3 8.3 0 1 0 20 15',
  close:'M5.5 5.5L18.5 18.5M5.5 18.5L18.5 5.5',
  back:'M10 5L3 12L10 19M4 12H21',
  scan:'M9 4H4V9M15 4H20V9M4 15V20H9M15 20H20V15M7 12H17',
  backup:'M3 4H21V8H3ZM5 8V20H19V8M12 17V11M9 14L12 11L15 14',
  history:'M3 4V10H9M3.5 10A8.5 8.5 0 1 1 4 15M12 7V12L15 14',
  folder:'M2.5 6V4.5H9L11.5 7H21V19H3ZM3 10H21',
  app:'M3 4H21V20H3ZM3 9H21M6 6.5H7M10 6.5H11',
  cli:'M3 4H21V20H3ZM6 9L10 12L6 15M12 15H17',
  npm:'M3 7L12 2L21 7V17L12 22L3 17ZM3 7L12 12L21 7M12 12V22M8 4.5L17 9.5V13',
  settings:'M8.5 5L10 2.8H14L15.5 5L18.5 5.2L20.5 8.6L19 11V13L20.5 15.4L18.5 18.8L15.5 19L14 21.2H10L8.5 19L5.5 18.8L3.5 15.4L5 13V11L3.5 8.6L5.5 5.2ZM15.5 12A3.5 3.5 0 1 1 8.5 12A3.5 3.5 0 1 1 15.5 12Z',
  help:'M21 12A9 9 0 1 1 3 12A9 9 0 1 1 21 12ZM9 9A3 2.5 0 1 1 13 11.5Q12 12 12 13.5M12 16.8V17',
  file:'M5 3H14L19 8V21H5ZM14 3V8H19M8 12H16M8 16H14',
  success:'M21 12A9 9 0 1 1 3 12A9 9 0 1 1 21 12ZM8 12L11 15L16 9',
  alert:'M21 12A9 9 0 1 1 3 12A9 9 0 1 1 21 12ZM12 7V13M12 16.3V16.6',
  check:'M4 12L10 18L20 6',
  copy:'M8 8H20V21H8ZM4 16V3H16',
  link:'M10 14A4 4 0 0 0 15.7 14.3L19 11A4 4 0 0 0 13.3 5.3L12 6.6M14 10A4 4 0 0 0 8.3 9.7L5 13A4 4 0 0 0 10.7 18.7L12 17.4'
};

function icon(name, size = 17) {
  return '<svg aria-hidden="true" viewBox="0 0 24 24" width="'+size+'" height="'+size+
    '" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"><path d="'+
    iconPaths[name]+'"></path></svg>';
}
for (const span of $$('[data-icon]')) span.innerHTML = icon(span.dataset.icon);

function esc(value) {
  return String(value ?? '').replace(/[&<>"']/g, char =>
    ({'&':'&amp;', '<':'&lt;', '>':'&gt;', '"':'&quot;', "'":'&#39;'})[char]);
}
function safeText(value) {
  return String(value ?? '').replace(/[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/g,'�');
}
function display(value) { return esc(safeText(value)); }
function errorText(error) { return String(error?.message || error || '请稍后重试。'); }
function count(value) { return number.format(value); }
function bytes(size) {
  if (!Number.isFinite(size) || size < 0) return '—';
  let index = 0;
  while (size >= 1024 && index < 4) { size /= 1024; index++; }
  return Number(size.toFixed(index ? size >= 100 ? 0 : (size >= 10 ? 1 : 2) : 0)) + ' ' + ['B','KB','MB','GB','TB'][index];
}
function shortDate(value, time = false) {
  const date = new Date(value);
  if (!Number.isFinite(date.getTime())) return '—';
  const pad = n => String(n).padStart(2,'0');
  return [date.getFullYear(),pad(date.getMonth()+1),pad(date.getDate())].join('-') +
    (time ? ' '+pad(date.getHours())+':'+pad(date.getMinutes()) : '');
}
function clipped(value, className = '') {
  const text = display(value || '—');
  return '<span class="clip '+className+'" title="'+text+'">'+text+'</span>';
}
function locationText(value) {
  if (!value) return '—';
  const i = Math.max(value.lastIndexOf('\\'),value.lastIndexOf('/'))+1;
  const end=Math.max(0,i-1);
  const head=value.slice(0,end);
  const split=Math.max(0,head.lastIndexOf('\\'),head.lastIndexOf('/'));
  return '<span class="path" title="'+display(value)+'"><span>'+display(head.slice(0,split))+
    '</span><span class="parent-dir">'+display(head.slice(split))+'</span><b>'+display(value.slice(end))+'</b></span>';
}
function appIcon(app, size=18) {
  const src = ui.icons.get(app.id);
  const type = ['cli','winget','scoop'].includes(app.kind) ? 'cli' : ['npm','pnpm','bun','yarn'].includes(app.kind) ? 'npm' : 'app';
  const image = src ? '<img width="'+size+'" height="'+size+'" src="'+esc(src)+'" alt="">' : icon(type,size);
  return '<span class="app-icon '+type+'" aria-hidden="true">'+image+'</span>';
}
const packageNames = new Map([
  ['@anthropic-ai/claude-code','Claude Code'],['@openai/codex','Codex CLI'],['@openai/codex-cli','Codex CLI'],
  ['@google/gemini-cli','Gemini CLI'],['opencode-ai','OpenCode'],['@opencode/cli','OpenCode'],['@opencode-ai/cli','OpenCode']
]);
function productName(app) {
  return (['npm','pnpm','bun','yarn'].includes(app.kind) && packageNames.get(app.name.toLowerCase())) || app.name;
}
function fullName(app) {
  return productName(app) === app.name ? app.name : productName(app) + '  ·  ' + app.name;
}
// Hide only a redundant suffix when the exact version has its own column.
// Keep registry names, action tokens, search keys and confirmations intact.
function listName(app) {
  const name=productName(app);
  const version=app.version?.trim();
  if (!version || !version.includes('.') || !name.endsWith(' '+version)) return name;
  return name.slice(0,-version.length-1).replace(/\s+(?:版本|version)$/i,'').trim() || name;
}
function sourceLabel(app) {
  if (app.kind==='msix') return 'MSIX';
  if (app.kind==='cli') return app.installType.includes('官方安装器')?'CLI · 官方安装器':'独立 CLI · PATH';
  if (app.kind==='yarn') return 'Yarn Classic';
  if (app.kind==='bun') return 'Bun 全局包';
  if (app.kind==='app') {
    if (app.installType.includes('macOS')) return 'macOS';
    return app.installType.includes('MSI') ? 'Windows · MSI' : 'Windows';
  }
  return app.installType;
}
function selectedApp() {
  return ui.visible.find(item => item.id === ui.selected);
}
function go(view) {
  ui.view = view;
  for (const section of $$('main')) section.hidden = section.id !== 'view-'+view;
}
function showDialog(title, body, actions, initial = '[data-close]', style = '') {
  if (popup.open) popup.close();
  popup.className = style;
  popup.innerHTML = '<header><h2 id="dialog-title">'+esc(title)+'</h2><button id="dialog-close" data-close aria-label="关闭">'+
    icon('close')+'</button></header><section class="dialog-content">'+body+
    '</section><footer class="foot">'+actions+'</footer>';
  for (const button of $$('[data-close]',popup)) button.onclick = () => popup.close();
  popup.showModal();
  ($(initial,popup) || $('#dialog-close')).focus();
}
function showError(title, error, retry) {
  showDialog(title, '<div class="message"><span class="error">'+icon('alert',23)+'</span><p class="select">'+
    esc(errorText(error))+'</p></div>', '<button id="close-error" data-close>关闭</button>'+
    (retry ? '<button id="retry" class="primary">重试</button>':''),'#close-error');
  if (retry) $('#retry').onclick = () => {popup.close();retry();};
}
function inlineError(error) {
  const slot = $('#form-error');
  if (!slot || !popup.open) return showError('操作未完成',error);
  slot.hidden = false;
  slot.textContent = errorText(error);
  slot.scrollIntoView({block:'nearest'});
}
async function work(label, info, task) {
  if (ui.busy) throw Error('请等待当前操作完成。');
  ui.busy = true;
  const priorFocus=document.activeElement;
  $('#busy progress').removeAttribute('value');
  $('#busy .transfer').hidden=true;
  $('#stop-transfer').hidden=true;
  $('#stop-transfer').disabled=false;
  ui.transfer=null;
  $('#busy-label').textContent = label;
  $('#busy-info').textContent = info;
  const handle = setTimeout(() => busyBox.showModal(), 140);
  for (const view of $$('main')) view.inert = true;
  if (popup.open) popup.inert = true;
  try { return await task(); }
  finally {
    clearTimeout(handle);
    for (const view of $$('main')) view.inert = false;
    popup.inert = false;
    ui.busy = false;
    ui.transfer=null;
    if (busyBox.open) busyBox.close();
    if (priorFocus?.isConnected) priorFocus.focus({preventScroll:true});
  }
}
busyBox.oncancel = event => event.preventDefault();
window.__TAURI__.event.listen('transfer-progress',({payload:p})=>{
  if (!ui.busy || (ui.transfer && ui.transfer.id!==p.id)) return;
  ui.transfer=p;
  const label={download:'正在下载便携版',backup:'正在创建备份',verify:'正在校验文件',restore:'正在恢复副本',
    recheck:'备份已校验，正在复核安装状态',clean:'正在清理选中的文件'}[p.phase];
  const bar=$('#busy progress');
  const fraction=p.total ? p.done/p.total : 0;
  const percent=Math.floor(fraction*100);
  $('#busy-label').textContent=label+'…'+(p.total?'　'+percent+'%':'');
  if (p.total) bar.value=fraction;
  else bar.removeAttribute('value');
  if (p.phase==='download') $('#busy-info').textContent=p.cancellable?'下载后将核对文件大小与 SHA-256。':'正在检查下载文件并保存 ZIP。';
  if (p.phase==='recheck') $('#busy-info').textContent='如发现其他安装仍在使用数据，将保留原文件。';
  if (p.phase==='clean') $('#busy-info').textContent='仅清理已通过备份校验且没有发生变化的文件。';
  const stop=$('#stop-transfer');
  stop.hidden=!p.cancellable;
  $('#busy .transfer').hidden=!p.total&&!p.cancellable;
  $('#transfer-value').textContent=!p.total?'':p.phase==='clean'?
    count(p.done)+' / '+count(p.total)+' 个文件':bytes(p.done)+' / '+bytes(p.total);
});
$('#stop-transfer').onclick=async ()=>{
  const progress=ui.transfer;
  if (!progress?.cancellable) return;
  $('#stop-transfer').disabled=true;
  try {
    const stopped=await invoke('cancel_transfer',{id:progress.id});
    if (ui.transfer?.id===progress.id && stopped) $('#busy-info').textContent='正在取消，原文件将保留。';
  } catch {
    $('#stop-transfer').disabled=false;
  }
};
popup.oncancel = event => { if (ui.busy) event.preventDefault(); };
async function openFolder(path) {
  try { await invoke('open_path', {path}); } catch (error) { inlineError(error); }
}
function settingMessage() {
  return '<div id="form-error" class="error select" role="alert" hidden></div>';
}
function bindAction(selector, callback) {
  const element = $(selector);
  if (element) element.onclick = callback;
}
