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
  return Boolean(app && !ui.busy && !ui.loading && !ui.error && ui.view==='list' && !popup.open && active?.id===app.id &&
    active.actionToken && active.actionToken===app.actionToken);
}
function inTab(app) {
  return ui.filter==='all'||(ui.filter==='ai' ? app.aiProfile : app.backupProfile);
}
function searchKey(app) {
  // A Win32 registry ID contains "Microsoft" even for unrelated software.
  const packageId=['msix','cli','npm','pnpm','bun','yarn','scoop','winget'].includes(app.kind)||app.id.startsWith('macapp|')?app.id:'';
  return [productName(app),app.name,packageId,app.publisher,app.installType,app.version,app.aiProfile,sourceLabel(app),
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
  const loading=ui.loading;
  const partial=ui.partial.length;
  const measured=ui.visible.filter(a=>a.sizeKb>0);
  const size=measured.reduce((sum,a)=>sum+a.sizeKb,0);
  $('#st-count').textContent=(loading?'已读取 ':ui.visible.length===ui.apps.length?'共 ':'显示 ')+count(ui.visible.length)+' 项';
  $('#inventory-status').textContent=loading?'正在核对安装信息…':'';
  $('#st-sel').textContent=loading?'':size
    ? '已知大小 '+bytes(size*1024)+(measured.length===ui.visible.length?'':' · '+count(ui.visible.length-measured.length)+' 项未知')
    : '';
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
function bundleOnly(app) {
  return app.id==='macapp|com.apple.garageband10' || app.id.startsWith('macapp|com.unity3d.unityeditor5.x|');
}
function accessNote(app) {
  if (ui.error) return '清单未刷新，请重试';
  if (app.kind==='msix' && ui.partial.includes('MSIX')) return '权限未核实';
  if (ui.loading) return '正在核对安装信息';
  if (app.id==='macapp|com.eyelocal.aicleaner') return '当前应用，不能自行卸载';
  if (!app.canUninstall && app.id.startsWith('macapp|com.apple.')) return 'Apple 应用保护';
  if (!app.canUninstall && managedPackage(app)) return '仅查看，未核实管理器或唯一安装位置';
  if (!app.canUninstall) return '仅供查看，安装来源不支持卸载';
  if (bundleOnly(app)) return '仅移入废纸篓';
  if (app.backupProfile && ui.apps.some(a=>a.id!==app.id && a.backupProfile===app.backupProfile)) return '多个安装可能共用数据';
  return '';
}
function showDetails() {
  const app=selectedApp();
  const pane=$('#pane');
  const actionable=Boolean(app && !ui.loading && !ui.error && app.actionToken);
  const backup=Boolean(app?.backupProfile);
  const limited=Boolean(app && (bundleOnly(app) || app.id.startsWith('macapp|com.apple.') || app.id==='macapp|com.eyelocal.aicleaner'));
  $('#btn-uninstall').disabled=!actionable || !app.canUninstall;
  $('#btn-uninstall').hidden=Boolean(app && !app.canUninstall);
  $('#btn-uninstall').lastChild.textContent=app?.id.startsWith('macapp|')&&!limited?'一键卸载…':'卸载…';
  $('#btn-scan').disabled=!actionable || limited;
  $('#btn-scan').hidden=limited;
  $('#scan-label').textContent=app?.id.startsWith('macapp|')?'应用内清理':'查看数据';
  $('#btn-backup').hidden=!backup;
  $('#btn-backup').disabled=!actionable || !backup;
  pane.hidden=!app;
  const summary=$('#selection-summary');
  if (!app) {
    summary.replaceChildren();
    $('#pane-icon').replaceChildren();
    return;
  }
  $('#pane-icon').innerHTML=appIcon(app,30);
  const note=accessNote(app);
  const path=app.kind==='msix'?app.id.slice(5):app.installLocation;
  summary.innerHTML='<div class="detail-title">'+clipped(fullName(app),'bold select')+
      (note?clipped(note,'detail-type'):'')+'</div>'+
    '<div class="detail-bottom select">'+(path?locationText(path):clipped(app.installType))+'</div>';
}
function paintRowIcons() {
  for (const row of rows.children) {
    const app=ui.visible[Number(row.dataset.index)];
    const cell=$('.app-icon',row);
    if (ui.icons.get(app.id) && !cell.querySelector('img')) cell.outerHTML=appIcon(app);
  }
  if (selectedApp()) $('#pane-icon').innerHTML=appIcon(selectedApp(),30);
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
  ui.visible=ui.apps.filter(app=>inTab(app)&&query.every(term=>app.keywords.includes(term)||
    (/[\\/]/.test(term)&&app.installLocation?.normalize('NFKC').toLowerCase().includes(term)))).sort(order);
  if (!selectedApp()) ui.selected=null;
  for (const button of $$('[data-sort]')) {
    const active=button.dataset.sort===ui.sort;
    button.parentElement.setAttribute('aria-sort',active?(ui.descending?'descending':'ascending'):'none');
  }
  observer.disconnect();
  rows.innerHTML=ui.visible.map((app,i)=>{
    const alias=productName(app)!==app.name;
    const label=listName(app);
    const detail=alias?'<span class="package">'+display(app.name)+'</span>':'';
    return '<tr id="sw-'+i+'" data-index="'+i+'" aria-selected="'+(app.id===ui.selected)+'">'+
      '<td><div class="name-cell" title="'+display(fullName(app))+'">'+appIcon(app)+
      '<span class="clip">'+display(label)+'</span>'+detail+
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
  syncActive();
  showDetails();
  if (scroll || row.getBoundingClientRect().bottom>scrollList.getBoundingClientRect().bottom) {
    row.scrollIntoView({block:'nearest'});
  }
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
      {text:$('#btn-uninstall').textContent.trim(),enabled:Boolean(app.canUninstall),action:()=>askUninstall(app)},
      ...($('#btn-scan').hidden?[]:[{text:$('#scan-label').textContent+'…',action:()=>showPreview(app,false)}]),
      ...(app.backupProfile?[{text:'备份会话…',action:()=>showPreview(app,true)}]:[]),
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
rows.ondblclick=event=>{
  const row=event.target.closest('tr[data-index]');
  const app=selectedApp();
  if (!row || ui.visible[Number(row.dataset.index)]?.id!==app?.id) return;
  if (app?.canUninstall) askUninstall(app);
  else appActions(app);
};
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
  const rowHeight=rows.firstElementChild?.offsetHeight||29;
  const page=Math.max(1,Math.floor((scrollList.clientHeight-$('#list-head').offsetHeight)/rowHeight)-1);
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
  if (key==='Escape') {
    if (search.value) clearSearch();
    else if (ui.selected) {
      ui.selected=null;
      $('tr[aria-selected="true"]',rows)?.setAttribute('aria-selected','false');
      syncActive();
      showDetails();
      scrollList.focus({preventScroll:true});
    }
  }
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
