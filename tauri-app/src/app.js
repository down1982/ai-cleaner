'use strict';

const search=$('#search');
const rows=$('#list-rows');
const scrollList=$('#scroll-list');
const natural=new Intl.Collator('zh-CN',{sensitivity:'base',numeric:true});
const IS_MAC=/Mac|iPhone|iPad/i.test(navigator.platform||navigator.userAgent||'');
const iconQueue=new Set();
let loadingIcons=false;
let reloadTimer=0;

function canActOn(app) {
  const active=selectedApp();
  return Boolean(app && !ui.busy && !ui.loading && ui.view==='list' && !popup.open && active?.id===app.id &&
    active.actionToken && active.actionToken===app.actionToken);
}
function inTab(app) {
  return ui.filter==='all'||(ui.filter==='ai' ? app.aiProfile : app.backupProfile);
}
function searchKey(app) {
  return [productName(app),app.name,app.publisher,app.installType,app.version,app.aiProfile,sourceLabel(app),
    app.kind==='msix'?'桌面 商店':'',app.kind==='cli'?'命令行':''].join(' ').normalize('NFKC').toLowerCase();
}
function order(a,b) {
  const get=app=>ui.sort==='name'?productName(app):ui.sort==='source'?sourceLabel(app):app[ui.sort];
  const av=get(a),bv=get(b);
  if (Boolean(av)!==Boolean(bv)) return av?-1:1;
  const cmp=ui.sort==='sizeKb' ? av-bv : natural.compare(av || '',bv || '');
  return (ui.descending?-cmp:cmp) || natural.compare(a.name,b.name) || natural.compare(a.id,b.id);
}

function renderStatus() {
  const active=selectedApp();
  const loading=ui.loading;
  const partial=ui.partial.length;
  $('#st-count').textContent=loading?'已读取 '+count(ui.apps.length)+' 个程序':'共 '+count(ui.apps.length)+' 个程序';
  $('#st-sel').textContent=active ? '已选 1 项'+(active.sizeKb?'  ·  '+bytes(active.sizeKb*1024):'') : '未选择';
  $('#inventory-status').textContent=loading?(!ui.apps.length?'正在读取桌面软件…':ui.apps.some(app=>app.kind==='msix')?'正在核对商店应用的卸载权限…':'正在查找商店应用和命令行工具…'):
    ui.visible.length!==ui.apps.length ? '显示 '+count(ui.visible.length)+' 项' : '';
  const warning=$('#warning');
  const scope=ui.partial.map(source=>source==='MSIX'?'商店应用的安装和卸载权限':source).join('、');
  const warnings=[ui.settingsError,ui.error,partial?'未能完整核对'+scope+'。已暂停清理，按 F5 重试。':''].filter(Boolean);
  warning.hidden=!warnings.length;
  warning.textContent=warnings.join(' ');
  $('#btn-refresh').disabled=loading;
  $('#btn-refresh').classList.toggle('loading',loading);
  if ($('#btn-audit')) $('#btn-audit').disabled=loading;
  $('#btn-settings').disabled=$('#st-rules').disabled=!ui.config;
  $('#clear').hidden=!search.value;
  $('.search .hint').hidden=Boolean(search.value);
  for (const button of $$('[data-tab]')) button.setAttribute('aria-pressed',String(button.dataset.tab===ui.filter));
  $('#tab-all').textContent=count(ui.apps.length);
  $('#tab-ai').textContent=count(ui.apps.filter(app=>app.aiProfile).length);
  $('#tab-backup').textContent=count(ui.apps.filter(app=>app.backupProfile).length);
}
function showDetails() {
  const app=selectedApp();
  const pane=$('#pane');
  const actionable=Boolean(app && !ui.loading && app.actionToken);
  const backup=Boolean(actionable && app.backupProfile);
  $('#btn-uninstall').disabled=!actionable||!app.canUninstall;
  $('#btn-scan').disabled=!actionable;
  $('#btn-backup').disabled=!backup;
  $('#btn-backup').title=backup?'先查看范围，再创建 ZIP。不会卸载应用。':'在“支持备份”中选择 Codex 或 Claude Code。';
  if (!app) {
    pane.innerHTML='<div class="empty-pane"><span class="placeholder-icon">'+icon('app',31)+'</span><div>'+
      '<b>'+(ui.loading?'正在读取本机软件':'选择软件，查看安装详情')+'</b>'+
      '<div class="note">想先保存会话和配置？在“支持备份”中选择 Codex 或 Claude Code，无需卸载。</div></div></div>';
    return;
  }
  const pending=ui.loading && !app.actionToken && app.kind==='msix';
  const unavailable=app.kind==='msix' && ui.partial.includes('MSIX');
  const shared=Boolean(app.backupProfile && ui.apps.some(other=>other.id!==app.id&&other.backupProfile===app.backupProfile));
  const mode=app.backupProfile?(shared?'会话和配置可能由多个安装共用':'可备份本机会话和配置'):'残留仅供查看';
  const path=app.installLocation;
  const sourceId=app.kind==='msix' ? app.id.slice(5) : '';
  pane.innerHTML='<div id="pane-icon">'+appIcon(app,37)+'</div><div class="details">'+
    '<div class="detail-title">'+clipped(fullName(app),'bold select')+
    (app.aiProfile?'<span class="detail-type">AI 应用</span>':'')+
    (pending?'<span class="detail-type">核对权限中</span>':unavailable?'<span class="detail-type">权限未核实</span>':!app.canUninstall?'<span class="detail-type">不提供卸载</span>':'')+'</div>'+
    '<div class="detail-line"><span>版本</span>'+clipped(app.version,'select')+'<span>安装类型</span>'+
      clipped(app.installType,'select')+'<span>发布者</span>'+clipped(app.publisher,'select')+'</div>'+
    '<div class="detail-bottom"><span>'+(sourceId?'包标识':app.kind==='cli'?'启动文件':'安装位置')+'</span>'+
    (sourceId?clipped(sourceId,'select'):path?locationText(path):'<span class="note">未提供</span>')+'</div></div>'+
    '<div class="pane-actions"><div class="action-line">'+
    (app.backupProfile?'<button id="pane-backup" class="primary" '+(backup?'':'disabled')+'>备份会话…</button>':'')+
    (app.canUninstall||pending?'<button id="pane-uninstall" '+(actionable?'':'disabled')+'>卸载…</button>':'')+
    '<button id="pane-scan" '+(actionable?'':'disabled')+'>应用内清理…</button></div>'+
    '<div class="note">'+mode+'</div></div>';
  bindAction('#pane-backup',()=>showPreview(app,true));
  bindAction('#pane-uninstall',()=>askUninstall(app));
  bindAction('#pane-scan',()=>showPreview(app,false));
}
function paintRowIcons() {
  for (const row of rows.children) {
    const app=ui.visible[Number(row.dataset.index)];
    const cell=$('.app-icon',row);
    if (ui.icons.get(app.id) && !cell.querySelector('img')) cell.outerHTML=appIcon(app);
  }
  if (selectedApp() && $('#pane-icon')) $('#pane-icon').innerHTML=appIcon(selectedApp(),37);
}
async function loadIcons() {
  if (loadingIcons) return;
  loadingIcons=true;
  try {
    while (iconQueue.size) {
      const ids=[...iconQueue].slice(0,22);
      for (const id of ids) iconQueue.delete(id);
      const icons=await invoke('app_icons',{ids}).catch(()=>({}));
      for (const id of ids) {
        ui.icons.set(id,icons[id]||'');
        iconQueue.delete(id);
      }
      paintRowIcons();
    }
  } finally {loadingIcons=false;}
}
const observer=new IntersectionObserver(entries=>{
  for (const entry of entries) {
    if (!entry.isIntersecting || !entry.target.isConnected) continue;
    const app=ui.visible[Number(entry.target.dataset.index)];
    if (app && !ui.icons.has(app.id) && ['app','msix'].includes(app.kind)) iconQueue.add(app.id);
    observer.unobserve(entry.target);
  }
  loadIcons();
},{root:scrollList,rootMargin:'140px 0px'});

function renderList(resetScroll=false) {
  const query=search.value.normalize('NFKC').trim().toLowerCase().split(/\s+/).filter(Boolean);
  ui.visible=ui.apps.filter(app=>inTab(app)&&query.every(term=>app.keywords.includes(term))).sort(order);
  if (!selectedApp()) ui.selected=null;
  for (const button of $$('[data-sort]')) {
    const active=button.dataset.sort===ui.sort;
    button.parentElement.setAttribute('aria-sort',active?(ui.descending?'descending':'ascending'):'none');
  }
  observer.disconnect();
  rows.innerHTML=ui.visible.map((app,i)=>{
    const alias=productName(app)!==app.name;
    const detail=alias?'<span class="package">'+display(app.name)+'</span>':'';
    return '<tr id="sw-'+i+'" data-index="'+i+'" aria-selected="'+(app.id===ui.selected)+'">'+
      '<td><div class="name-cell" title="'+display(fullName(app))+'">'+appIcon(app)+
      '<span class="clip">'+display(productName(app))+'</span>'+detail+
      (app.aiProfile&&ui.filter==='all'?'<span class="ai-mark">AI</span>':'')+'</div></td>'+
      '<td>'+clipped(app.publisher)+'</td><td>'+clipped(app.version)+'</td><td><span class="clip" title="'+
      display(app.installType)+'">'+display(sourceLabel(app))+'</span></td><td class="num">'+(app.sizeKb?bytes(app.sizeKb*1024):'—')+
      '</td><td>'+clipped(app.installDate)+'</td></tr>';
  }).join('');
  for (const row of rows.children) observer.observe(row);
  const empty=$('#empty');
  empty.hidden=Boolean(ui.visible.length);
  empty.innerHTML=ui.loading?'正在查找软件…':ui.error?'未能读取完整列表。按 F5 重新扫描。':
    query.length?'没有匹配的软件。<button class="link" id="reset-search">清空搜索</button>':
      ui.filter==='backup'?'未找到支持会话备份的 Codex 或 Claude Code 安装。':
      ui.filter==='ai'?'未识别到 AI 应用。可在设置中检查规则更新。':'没有读取到软件。';
  bindAction('#reset-search',clearSearch);
  if (resetScroll) scrollList.scrollTop=0;
  syncActive();
  showDetails();
  renderStatus();
}
function syncActive() {
  const row=$('tr[aria-selected="true"]',rows);
  if (row) scrollList.setAttribute('aria-activedescendant',row.id);
  else scrollList.removeAttribute('aria-activedescendant');
}
function selectRow(index, scroll=false) {
  const app=ui.visible[index];
  if (!app) return;
  $('tr[aria-selected="true"]',rows)?.setAttribute('aria-selected','false');
  ui.selected=app.id;
  const row=rows.children[index];
  row.setAttribute('aria-selected','true');
  if (scroll) row.scrollIntoView({block:'nearest'});
  syncActive();
  showDetails();
  renderStatus();
}
function switchTab(key) {
  if (ui.filter===key) return;
  ui.filter=key;
  renderList(true);
  $('tr[aria-selected="true"]',rows)?.scrollIntoView({block:'nearest'});
}
function clearSearch() {
  search.value='';
  search.focus();
  renderList(true);
}
function publishInventory(apps) {
  ui.apps=apps.map(app=>({...app,keywords:searchKey(app)}));
  renderList();
  $('tr[aria-selected="true"]',rows)?.scrollIntoView({block:'nearest'});
}
async function reload() {
  if (ui.loading || ui.view!=='list' || popup.open || ui.busy) return;
  clearTimeout(reloadTimer);
  ui.rulesChanged=false;
  ui.error='';
  ui.partial=[];
  ui.loading=true;
  showDetails();
  renderStatus();
  // A late preview may never replace the final list or the user's search.
  let final=false;
  const preview=new window.__TAURI__.core.Channel();
  preview.onmessage=apps=>{ if (!final && apps.length) publishInventory(apps); };
  try {
    const inventory=await invoke('list_inventory',{preview,showPreview:!ui.apps.length});
    final=true;
    if (!inventory.win32Complete) ui.partial.push('Windows 桌面软件');
    if (!inventory.msixComplete) ui.partial.push('MSIX');
    if (!inventory.npmComplete) ui.partial.push('全局包');
    ui.loading=false;
    publishInventory(inventory.apps);
    await refreshRules();
  } catch(error) {
    final=true;
    ui.error='扫描未完成。'+errorText(error);
    ui.loading=false;
    renderList();
  }
  if (ui.rulesChanged) requestReload();
}
function requestReload() {
  ui.rulesChanged=true;
  clearTimeout(reloadTimer);
  if (!ui.loading&&!ui.busy&&!popup.open&&ui.view==='list') reloadTimer=setTimeout(reload,130);
}
popup.addEventListener('close',()=>{if(ui.rulesChanged)requestReload();});

async function contextActions(app) {
  if (!canActOn(app)) return;
  let menu;
  try {
    menu=await window.__TAURI__.menu.Menu.new({items:[
      {text:'备份会话…',enabled:Boolean(app.backupProfile),action:()=>showPreview(app,true)},
      {text:'预览残留',action:()=>showPreview(app,false)},
      {text:'卸载…',enabled:Boolean(app.canUninstall),action:()=>askUninstall(app)},
      {item:'Separator'},
      {text:'安装详情',action:()=>appActions(app)}
    ]});
    await menu.popup();
  } catch { appActions(app); }
  finally { if (menu) await menu.close().catch(()=>{}); }
}
rows.onclick=event=>{
  const row=event.target.closest('tr[data-index]');
  if (!row) return;
  scrollList.focus({preventScroll:true});
  selectRow(Number(row.dataset.index));
};
rows.ondblclick=()=>appActions(selectedApp());
rows.oncontextmenu=event=>{
  event.preventDefault();
  const row=event.target.closest('tr[data-index]');
  if (!row) return;
  scrollList.focus({preventScroll:true});
  selectRow(Number(row.dataset.index));
  contextActions(selectedApp());
};
scrollList.onkeydown=event=>{
  if (event.target!==scrollList||!ui.visible.length||event.isComposing) return;
  const last=ui.visible.length-1;
  const pos=ui.visible.findIndex(app=>app.id===ui.selected);
  const page=Math.max(1,Math.floor((scrollList.clientHeight-30)/29)-1);
  const destinations={ArrowDown:pos+1,ArrowUp:pos<0?last:pos-1,Home:0,End:last,PageUp:pos-page,PageDown:pos+page};
  if (Object.hasOwn(destinations,event.key)) {
    event.preventDefault();
    selectRow(Math.max(0,Math.min(last,destinations[event.key])),true);
  } else if (event.key==='Enter') {
    event.preventDefault();
    if (pos===-1) selectRow(0,true); else appActions(selectedApp());
  } else if (event.key==='Delete') {
    event.preventDefault();askUninstall(selectedApp());
  } else if (event.key==='ContextMenu' || event.key==='F10'&&event.shiftKey) {
    event.preventDefault();contextActions(selectedApp());
  } else if (event.key.length===1&&!event.altKey&&!event.metaKey&&!event.ctrlKey&&event.key!==' ') {
    event.preventDefault();search.value=event.key;search.focus();renderList(true);
  }
};
search.oninput=()=>renderList(true);
search.onkeydown=event=>{
  if (event.isComposing||!['Enter','ArrowDown','ArrowUp'].includes(event.key)||!ui.visible.length) return;
  event.preventDefault();
  scrollList.focus();
  const pos=ui.visible.findIndex(app=>app.id===ui.selected);
  selectRow(event.key==='ArrowUp'?ui.visible.length-1:Math.max(0,pos),true);
};
for (const button of $$('[data-sort]')) {
  button.onclick=()=>{
    const key=button.dataset.sort;
    ui.descending=ui.sort===key?!ui.descending:['installDate','sizeKb'].includes(key);
    ui.sort=key;
    renderList(true);
  };
}
for (const button of $$('[data-tab]')) button.onclick=()=>switchTab(button.dataset.tab);
$('#clear').onclick=clearSearch;
$('#btn-uninstall').onclick=()=>askUninstall(selectedApp());
$('#btn-backup').onclick=()=>showPreview(selectedApp(),true);
$('#btn-scan').onclick=()=>showPreview(selectedApp(),false);
$('#btn-refresh').onclick=reload;
$('#btn-history').onclick=()=>showHistory();
if ($('#btn-audit')) $('#btn-audit').onclick=()=>showAudit();
$('#st-rules').onclick=$('#btn-settings').onclick=settings;
$('#btn-help').onclick=$('#st-version').onclick=help;

if (IS_MAC) {
  const hint=$('.search .hint');
  if (hint) hint.textContent='⌘F';
  $('#btn-refresh').title='刷新软件列表 (⌘R)';
}

document.addEventListener('keydown',event=>{
  const {key,ctrlKey,metaKey}=event;
  const mod=IS_MAC?(metaKey||ctrlKey):ctrlKey;
  if (key==='F5' || key==='F1' || mod && ['f','p','r','s','o','u'].includes(key.toLowerCase())) event.preventDefault();
  if (ui.busy || popup.open || event.isComposing) return;
  if (key==='F1') {help();return;}
  if (ui.view!=='list') {
    if (key==='Escape') returnToList();
    if ((key==='F5'||(mod&&key.toLowerCase()==='r'))&&ui.view==='preview') rescanPreview();
    if (mod&&key.toLowerCase()==='f'&&ui.view==='preview'&&$('#preview-search')) {
      $('#preview-search').focus();$('#preview-search').select();
    }
    return;
  }
  if (mod&&key.toLowerCase()==='f') {search.focus();search.select();}
  if (key==='F5'||mod&&key.toLowerCase()==='r') reload();
  if (key==='Escape'&&search.value) clearSearch();
},true);
document.addEventListener('contextmenu',event=>{
  if (!event.target.closest('input,textarea,.select,.path')) event.preventDefault();
});
document.addEventListener('dragover',event=>event.preventDefault());
document.addEventListener('drop',event=>event.preventDefault());
window.__TAURI__.event.listen('operation-active',()=>{
  $('#busy-info').textContent='正在处理文件或核对安装状态。请等待操作完成后再关闭窗口。';
});
window.__TAURI__.event.listen('rules-updated',async event=>{
  await refreshRules();
  if (event.payload===true) requestReload();
});
async function start() {
  search.focus();
  const scanning=reload();
  try {
    const [config,warning,version]=await Promise.all([invoke('get_config'),invoke('config_warning'),window.__TAURI__.app.getVersion()]);
    ui.config=config;
    ui.settingsError=warning || '';
    ui.version=version;
    $('#st-version').textContent='v'+version;
  } catch (error) { ui.settingsError='读取设置失败。'+errorText(error); }
  renderStatus();
  await scanning;
}
start();
