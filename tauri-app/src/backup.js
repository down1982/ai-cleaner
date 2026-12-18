'use strict';

const IN_APP_TABS = [
  ['all', '全部'],
  ['cache', '缓存日志'],
  ['runtime', '运行时'],
  ['session', '会话'],
  ['skill', '技能插件'],
  ['config', '配置'],
];

async function showPreview(app, backupOnly, afterUninstall=false) {
  if (!app || ui.busy || (ui.view==='list' && !afterUninstall && !canActOn(app))) return;
  const inApp = !backupOnly && !afterUninstall;
  const title=backupOnly?'正在核对备份范围…':inApp?'正在盘点应用内资产与会话来源…':'正在扫描残留…';
  try {
    const result=await work(title,'正在检查安装来源和文件状态，尚未写入或删除文件。',()=>
      backupOnly ? invoke('prepare_backup',{appId:app.id,actionToken:app.actionToken}) :
      inApp ? invoke('scan_in_app',{appId:app.id}) :
        invoke('scan_leftovers',{appId:app.id}));
    const selected=new Set(result.items.filter(item=>item.selectable&&item.defaultSelected).map(item=>item.id));
    ui.preview={app,result,selected,afterUninstall,catFilter:'all',originOnly:false,skipBackupForCaches:false,focusedItemId:null};
    renderPreview();
    go('preview');
    $('#cancel-preview').focus();
    $('.file-list').scrollTop=0;
  } catch(error) {
    if (ui.view!=='list') await returnToList();
    else if (afterUninstall) requestReload();
    showError(afterUninstall?'卸载已完成，未能预览残留':backupOnly?'未创建备份':inApp?'无法扫描应用内资产':'无法预览残留',error,
      afterUninstall ? ()=>showPreview(app,false,true) : null);
  }
}
function itemDisposition(item) {
  const {result,selected,skipBackupForCaches}=ui.preview;
  if (!item.backup) return result.backupOnly ? '不备份' : '仅查看';
  if (result.backupOnly) return '备份';
  if (!selected.has(item.id)) return '保留';
  if (item.actionKind==='unlink_symlink') return '解绑链接';
  if (item.actionKind==='sqlite_delete') return '备份后删会话';
  if (result.inApp && skipBackupForCaches && (item.category==='cache' || item.category==='runtime')) {
    return '直接清理';
  }
  return '备份后清理';
}
function matchesFilter(item, tab) {
  return tab==='all' || item.category===tab;
}
function visibleItems() {
  const {result,catFilter,originOnly}=ui.preview;
  return result.inApp ? result.items.filter(i=>matchesFilter(i,catFilter)&&(!originOnly||Boolean(i.lineageTag))) : result.items;
}
function lineagePill(item) {
  if (!item.lineageTag) return '';
  const tip=display(item.lineageDetail || item.lineageSource || '');
  if (item.lineageTag==='symlink') return '<span class="lineage-pill symlink" title="'+tip+'">软链</span>';
  if (item.lineageTag==='copied') return '<span class="lineage-pill copied" title="'+tip+'">拷贝</span>';
  if (item.lineageTag==='copied_modified') return '<span class="lineage-pill modified" title="'+tip+'">已改</span>';
  if (item.lineageTag==='orphan_residue') return '<span class="lineage-pill orphan" title="'+tip+'">残留</span>';
  return '';
}
function renderPreviewFilters() {
  const box=$('#preview-filters');
  const p=ui.preview;
  const {result}=p;
  if (!result.inApp) {
    box.hidden=true;
    box.innerHTML='';
    return;
  }
  const inTab=i=>matchesFilter(i,p.catFilter);
  const originCount=result.items.filter(i=>inTab(i)&&i.lineageTag).length;
  if (!originCount) p.originOnly=false;
  const tabs=IN_APP_TABS.map(([id,label])=>{
    const cnt=id==='all'?result.items.length:result.items.filter(i=>matchesFilter(i,id)).length;
    if (id!=='all' && !cnt) return '';
    return '<button type="button" data-pfilter="'+id+'" aria-pressed="'+(p.catFilter===id)+'">'+label+' '+count(cnt)+'</button>';
  }).join('');
  const origin=originCount ? '<span class="spacer"></span><button type="button" class="origin-toggle" data-origin-toggle aria-pressed="'+
    p.originOnly+'" title="只显示软链、拷贝副本或已卸载应用的残留">仅看拷贝/软链/残留 '+count(originCount)+'</button>' : '';
  box.hidden=false;
  box.innerHTML=tabs+origin;
  for (const btn of $$('button[data-pfilter]',box)) {
    btn.onclick=()=>{
      p.catFilter=btn.dataset.pfilter;
      renderPreview();
    };
  }
  const toggle=$('[data-origin-toggle]',box);
  if (toggle) toggle.onclick=()=>{
    p.originOnly=!p.originOnly;
    renderPreview();
  };
}
function renderPreview() {
  const {app,result:r,selected,afterUninstall,skipBackupForCaches,focusedItemId}=ui.preview;
  const only=r.backupOnly;
  const inApp=Boolean(r.inApp);
  const cleanup=Boolean(r.planId&&!only);
  const shown=visibleItems();
  const files=r.items.filter(i=>i.backup);
  const total=files.reduce((n,i)=>n+i.fileCount,0);
  const size=files.reduce((n,i)=>n+i.size,0);
  $('#preview-title').textContent=(only?'备份预览':inApp?'应用内清理':afterUninstall?'卸载后预览':'残留预览')+'  ·  '+productName(app);
  $('#preview-subtitle').innerHTML=appIcon(app,20)+clipped(fullName(app),'bold')+
    '<span class="secondary-text">'+display(app.installType)+'</span>'+
    (afterUninstall?'<span class="ok">'+icon('check',16)+'已卸载</span>':'')+
    '<span class="spacer"></span><span>'+(only&&r.planId?'将备份 '+count(total)+' 个文件，合计 '+bytes(size):'共 '+count(r.items.length)+' 项')+'</span>';
  $('#preview-info').hidden=!r.notice;
  $('#preview-info').textContent=r.notice || '';
  renderPreviewFilters();
  $('#files-col-main').textContent=inApp?'项目':'文件路径';
  $('#select-all').hidden=!cleanup;
  $('#select-all').disabled=!cleanup;
  $('#file-rows').innerHTML=shown.map((item)=>{
    const i=r.items.indexOf(item);
    const muted=!item.backup;
    const check=only?(item.backup?icon('check',16):''):'<input aria-label="选择'+display(item.owner)+'" type="checkbox" data-item="'+
      i+'" '+(selected.has(item.id)?'checked ':'')+(!item.selectable?'disabled':'')+'>';
    const unknown=item.kind!=='file'&&!item.backup;
    const rowCls=(muted?'readonly':'')+(focusedItemId===item.id?' row-focused':'');
    const rich=inApp&&item.title;
    const iconName=item.kind==='link'||item.lineageTag==='symlink'?'link':item.kind==='file'?'file':'folder';
    const nameCell=rich
      ? '<div class="name-cell rich-cell">'+icon(iconName,16)+'<div class="item-main"><div class="item-title-row"><span class="item-title clip" title="'+display(item.title)+'">'+
        display(item.title)+'</span>'+lineagePill(item)+'</div><div class="item-sub clip" title="'+display(item.subtitle||'')+'">'+display(item.subtitle||'')+'</div></div></div>'
      : '<div class="name-cell">'+icon(item.kind==='file'?'file':'folder',16)+locationText(item.path)+lineagePill(item)+'</div>';
    const sizeText=unknown?'—':item.kind==='link'?'0 B':bytes(item.size);
    return '<tr class="'+rowCls+(rich?' rich-row':'')+'" data-item-row="'+i+'"><td class="center">'+check+'</td>'+
      '<td>'+nameCell+'</td>'+
      '<td>'+display(item.kind==='link'?'目录链接':item.owner)+'</td><td class="num">'+(unknown?'—':count(item.fileCount))+
      '</td><td class="num">'+sizeText+'</td><td data-action="'+i+'">'+itemDisposition(item)+'</td></tr>';
  }).join('');
  $('#no-files').hidden=Boolean(shown.length);
  $('#archive').hidden=!r.planId;
  $('#archive').innerHTML=r.planId ?
    '<div class="archive-line"><span>备份文件</span>'+icon('backup',16)+clipped(r.zipName,'bold select')+'</div>'+
    '<div class="archive-line"><span>保存位置</span>'+icon('folder',16)+locationText(r.backupDir)+'</div>'+
    '<p class="note">ZIP 未加密，可能包含敏感信息。'+
    (only?'只复制上方标明“备份”的文件，不会卸载软件或删除原文件。':inApp?'会话、技能与配置默认先归档校验再清理；可随时在“备份记录”恢复。':'取消勾选的项目仍会备份，但不会清理。链接和凭据不会处理。')+'</p>'+
    (inApp?'<label class="inapp-cache-opt"><input type="checkbox" id="opt-skip-cache-backup" '+(skipBackupForCaches?'checked ':'')+'>缓存/运行时跳过归档（仅加速释放大缓存，会话与技能仍强制先归档）</label>':'')
    :'';
  if (inApp && $('#opt-skip-cache-backup')) {
    $('#opt-skip-cache-backup').onchange=e=>{
      ui.preview.skipBackupForCaches=Boolean(e.target.checked);
      refreshSelection();
    };
  }
  $('#commit').hidden=!r.planId;
  $('#commit').className=only?'primary':'danger';
  $('#cancel-preview').textContent=r.planId?'取消':'返回列表';
  refreshSelection();
}

function refreshSelection() {
  const {result:r,selected,skipBackupForCaches,focusedItemId}=ui.preview;
  const shown=visibleItems();
  const box=$('#select-all');
  const removable=shown.filter(item=>item.selectable);
  box.checked=Boolean(removable.length && removable.every(item=>selected.has(item.id)));
  box.indeterminate=removable.some(item=>selected.has(item.id)) && !box.checked;
  for (const input of $$('#file-rows input')) {
    const i=Number(input.dataset.item);
    const item=r.items[i];
    input.checked=selected.has(item.id);
    $('[data-action="'+i+'"]').textContent=itemDisposition(item);
  }
  $('#commit').disabled=!r.planId || (!r.backupOnly && !selected.size);
  const chosen=r.items.filter(i=>selected.has(i.id));
  const allDirectCaches=Boolean(r.inApp && skipBackupForCaches && chosen.length && chosen.every(i=>i.category==='cache'||i.category==='runtime'));
  $('#commit').textContent=r.backupOnly?'只备份':allDirectCaches?'清理 '+selected.size+' 项缓存':'备份并清理 '+selected.size+' 项';
  const focused=focusedItemId ? r.items.find(i=>i.id===focusedItemId) : null;
  let note='';
  if (focused?.lineageDetail) {
    note='<b>'+display(focused.lineageSource || '来源')+'</b>：'+display(focused.lineageDetail);
  } else if (focused?.actionKind==='sqlite_delete') {
    note='来自应用数据库，清理前会先完整备份，可随时恢复。 · <span class="select">'+display(focused.path)+'</span>';
  } else if (focused && r.inApp) {
    note='<span class="select">'+display(focused.path)+'</span>';
  } else if (r.backupOnly) {
    note='写入 ZIP 后，逐个校验文件内容。';
  } else if (r.planId) {
    const size=chosen.reduce((n,i)=>n+i.size,0);
    const files=chosen.reduce((n,i)=>n+i.fileCount,0);
    note=allDirectCaches
      ? '<b>已选 '+count(files)+' 个缓存/运行时文件 · '+bytes(size)+'</b>　已开启快速模式，直接安全清理，不写入归档 ZIP。'
      : '<b>已选 '+count(files)+' 个文件 · '+bytes(size)+'</b>　先备份所选文件，校验通过后再清理。';
  } else {
    note='此预览不会修改文件。';
  }
  $('#preview-notes').innerHTML=note;
}
$('#select-all').onchange=event=>{
  const {selected}=ui.preview;
  for (const item of visibleItems()) {
    if (!item.selectable) continue;
    if (event.target.checked) selected.add(item.id);
    else selected.delete(item.id);
  }
  refreshSelection();
};
$('#file-rows').onclick=event=>{
  if (event.target.tagName==='INPUT') return;
  const tr=event.target.closest('tr[data-item-row]');
  if (!tr) return;
  const item=ui.preview?.result.items[Number(tr.dataset.itemRow)];
  if (!item) return;
  ui.preview.focusedItemId=item.id;
  for (const row of $$('#file-rows tr')) row.classList.toggle('row-focused', row===tr);
  refreshSelection();
};
$('#file-rows').onchange=event=>{
  const {selected,result}=ui.preview;
  const item=result.items[Number(event.target.dataset.item)];
  if (!item?.selectable) return;
  if (event.target.checked) selected.add(item.id);
  else selected.delete(item.id);
  refreshSelection();
};

async function commitPreview() {
  const {result:r,selected,skipBackupForCaches}=ui.preview;
  if (ui.busy||!r.planId||(!r.backupOnly&&!selected.size)) return;
  const only=r.backupOnly;
  const inApp=Boolean(r.inApp);
  try {
    const result=await work(only?'正在备份会话和配置…':'正在处理与校验…',
      only?'将重新读取 ZIP 中的每个文件，核对 SHA-256。':'对需要归档的项目逐一校验 SHA-256 后清理。',()=>
        only ? invoke('save_backup',{planId:r.planId}) :
        inApp ? invoke('clean_in_app',{request:{planId:r.planId,itemIds:[...selected],skipBackupForCaches:Boolean(skipBackupForCaches)}}) :
          invoke('clean_items',{request:{planId:r.planId,itemIds:[...selected]}}));
    finish(only?{ok:true,backup:result,backupDir:r.backupDir}:result);
  } catch(error) {
    const detail=errorText(error);
    finish({ok:false,backupDir:r.backupDir,failure:{message:detail.includes('操作已取消')?'操作已取消，原文件已保留':
      only?'备份未完成，原文件已保留':'未执行清理，原文件已保留',detail}});
  }
}
function finish(result) {
  const {app,result:preview}=ui.preview;
  const retained = result.retainedFiles || [];
  const only=preview.backupOnly;
  const inApp=Boolean(preview.inApp);
  const title=!result.ok ? result.failure.message : only?'备份已通过校验':retained.length?'部分清理完成，其余文件已保留':'清理已完成';
  const body=$('#finish-detail');
  const filename=result.backup?.zipName;
  $('#finish-title').textContent=productName(app)+'  ·  '+(only?'会话备份':inApp?'应用内清理':'卸载后清理');
  const cancelled=title.includes('已取消');
  let summary='<div class="outcome '+(result.ok?'ok':cancelled?'':'error')+'">'+icon(result.ok?'success':cancelled?'back':'alert',25)+'<h2>'+esc(title)+'</h2></div>';
  let actions='';
  if (result.ok) {
    summary+='<p>'+(only ? '已备份 '+count(result.backup.zipEntries)+' 个文件。原文件未修改，软件未卸载。' :
      '实际清理 '+count(result.cleanedFiles)+' 个文件，释放 '+bytes(result.freedBytes)+'。'+
      (result.unselectedCount?'未选中的 '+result.unselectedCount+' 项已完整保留。':''))+'</p>';
    if (result.backup) {
      summary+='<dl><dt>ZIP 文件</dt><dd>'+display(filename)+'</dd><dt>保存位置</dt><dd>'+display(result.backupDir)+
        '</dd><dt>压缩包大小</dt><dd>'+bytes(result.backup.zipSize)+'</dd><dt>完整性</dt><dd>'+count(result.backup.zipEntries)+
        ' 个文件均已逐一校验</dd></dl>';
    }
    if (retained.length) {
      summary+='<details open><summary>'+count(retained.length)+' 个文件已变化或被占用，未清理</summary><div class="retained select">'+
        retained.map(path=>'<div>'+display(path)+'</div>').join('')+'</div></details>';
    }
    if (result.backup) {
      summary+='<p class="note">ZIP 未加密，请妥善保存。可在“备份记录”中校验，或恢复到一个新目录。</p>';
    }
    actions=(filename?'<button id="done-history">'+icon('history')+'备份记录</button>':'')+
      '<button id="done-open">'+icon('folder')+'打开备份目录</button>'+
      '<span class="spacer"></span><button class="primary" id="done">完成</button>';
  } else {
    if (cancelled) summary+='<p>本次没有生成新的备份。如需继续，请重新扫描。</p>';
    else summary+='<p class="select">'+esc(result.failure.detail)+'</p>'+
      (result.failure.zipKept?'<p class="select">已校验的备份　'+display(result.failure.zipKept)+'</p>':
        '<p>请关闭正在写入的应用，检查备份位置、剩余空间和文件权限，再重新扫描。</p>');
    actions='<button id="done-open">'+icon('folder')+'打开备份目录</button><span class="spacer"></span>'+
      '<button id="done">返回列表</button><button id="again" class="primary">重新扫描</button>';
  }
  body.innerHTML=summary;
  $('#finish-actions').innerHTML=actions;
  go('done');
  $('#done').onclick=returnToList;
  $('#done-open').onclick=()=>openFolder(result.backupDir);
  bindAction('#done-history',()=>showHistory(filename));
  bindAction('#again',rescanPreview);
  $('#done').focus();
}
function rescanPreview() {
  const {app,result,afterUninstall}=ui.preview;
  return showPreview(app,result.backupOnly,afterUninstall);
}
async function returnToList() {
  if (ui.busy) return;
  const planId=ui.preview?.result.planId;
  ui.preview=null;
  if (planId) await invoke('discard_preview',{planId}).catch(()=>{});
  go('list');
  if (ui.refreshOnReturn||ui.rulesChanged) {
    ui.refreshOnReturn=false;
    await reload();
  }
  $('#scroll-list').focus();
}
$('#go-back').onclick=$('#cancel-preview').onclick=$('#finish-back').onclick=returnToList;
$('#rescan').onclick=rescanPreview;
$('#commit').onclick=commitPreview;

async function pickBackupFolder(purpose) {
  try {return await invoke('choose_backup_folder',{purpose});}
  catch(error){inlineError(error);return null;}
}

async function showHistory(preferred,sourceId=null) {
  if (ui.busy) return;
  let records, total, dir;
  try {
    const listing=await work('正在读取备份记录…','只读取所选目录中的 AI Cleaner 备份清单。',()=>
      invoke('list_backups',{sourceId}));
    records=listing.records;
    total=listing.total;
    dir=listing.directory;
  } catch(error) {
    showDialog('无法读取备份记录','<p class="error select">'+display(errorText(error))+'</p>'+settingMessage(),
      '<button id="history-choose">选择其他目录…</button><button data-close>关闭</button>','#history-choose');
    $('#history-choose').onclick=chooseOther;
    return;
  }
  async function chooseOther(){
    const picked=await pickBackupFolder('history');
    if(picked) return showHistory(null,picked.id);
  }
  const previousChecks=new Map();
  let pos=Math.max(0,records.findIndex(record=>record.name===preferred));
  const cols='<colgroup><col style="width:153px"><col><col style="width:89px"><col style="width:100px"></colgroup>';
  const list='<div id="history-table" class="table-wrap" tabindex="0" aria-label="备份列表，使用上下键选择"><table role="grid">'+cols+
    '<thead><tr><th>备份时间</th><th>应用</th><th class="num">文件数</th><th class="num">ZIP 大小</th></tr></thead>'+
    '<tbody>'+records.map((record,i)=>'<tr data-index="'+i+'" id="backup-'+i+'"><td>'+shortDate(record.created,true)+
      '</td><td>'+clipped(record.problem?'清单异常 · '+record.name:productName({name:record.app,kind:'npm'}))+
      '</td><td class="num">'+(record.problem?'—':count(record.files))+'</td><td class="num">'+bytes(record.size)+'</td></tr>').join('')+
    '</tbody></table>'+(records.length?'':'<div class="empty">这个目录中没有 AI Cleaner 备份。<br>可选择其他目录，或在“支持备份”中选中应用，点击“备份会话…”。</div>')+'</div>';
  showDialog('备份记录',
    '<div class="history-head">'+locationText(dir)+
    (sourceId?'<button id="history-default">返回默认目录</button>':'')+
    '<button id="history-choose" title="临时查看其他目录，不改变备份设置">其他目录…</button>'+
    '<button id="history-refresh" title="刷新记录">'+icon('refresh',15)+'刷新</button></div>'+
    list+'<div id="record-detail"></div>'+settingMessage()+
    '<p class="note">'+(total>records.length?'共 '+count(total)+' 份，仅显示最近 '+count(records.length)+' 份。':'')+
    (sourceId?'这次选择不改变备份设置。':'')+'校验只核对 ZIP 与清单是否一致。请仅恢复自己创建的备份。</p>',
    '<button id="open-history">'+icon('folder',16)+'打开备份目录</button><span class="spacer"></span>'+
    '<button id="verify">校验</button><button id="recover">恢复到新目录…</button><button id="history-close" data-close>关闭</button>',
    records.length?'#history-table':'#history-close','history');
  const table=$('#history-table');
  function selectRecord(index) {
    pos=index;
    const item=records[pos];
    for (const row of $$('tbody tr',table)) row.setAttribute('aria-selected',String(Number(row.dataset.index)===index));
    $('#form-error').hidden=true;
    $('#verify').disabled=$('#recover').disabled=!item || Boolean(item.problem);
    $('#record-detail').innerHTML=item?clipped(item.name,'select')+
      (item.problem?'':'<div class="record-summary">'+display(item.groups.join('　'))+'　·　解压后 '+bytes(item.expandedBytes)+'</div>')+
      '<div id="verified" role="status" class="note"></div>':'';
    const status=$('#verified');
    if(status) {
      status.className=item.problem?'error':previousChecks.has(item.token)?'ok':'note';
      status.textContent=item.problem||previousChecks.get(item.token)||'尚未校验　恢复前会逐个核对文件。';
    }
    $('#backup-'+pos)?.scrollIntoView({block:'nearest'});
  }
  selectRecord(pos);
  table.onclick=event=>{
    const row=event.target.closest('tr[data-index]');
    if (!row) return;
    table.focus();
    selectRecord(Number(row.dataset.index));
  };
  table.onkeydown=event=>{
    if (!records.length) return;
    if (event.key==='ArrowDown'||event.key==='ArrowUp') {
      event.preventDefault();
      selectRecord(Math.max(0,Math.min(records.length-1,pos+(event.key==='ArrowDown'?1:-1))));
    }
  };
  $('#history-choose').onclick=chooseOther;
  if (sourceId) $('#history-default').onclick=()=>showHistory();
  $('#history-refresh').onclick=()=>showHistory(records[pos]?.name,sourceId);
  $('#open-history').onclick=()=>openFolder(dir);
  $('#verify').onclick=async ()=>{
    const item=records[pos];
    $('#form-error').hidden=true;
    previousChecks.delete(item.token);
    $('#verified').className='note';
    $('#verified').textContent='正在校验…';
    try {
      const verified=await work('正在校验备份…','逐个读取文件，对比清单中的 SHA-256。',()=>
        invoke('inspect_backup',{name:item.name,token:item.token,recover:false,sourceId,destinationId:null}));
      $('#verified').className='ok';
      $('#verified').textContent='校验通过。'+count(verified.files)+' 个文件，合计 '+bytes(verified.bytes)+'。';
      previousChecks.set(item.token,$('#verified').textContent);
    } catch(error){
      $('#verified').className='error';
      $('#verified').textContent='未完成校验';
      inlineError(error);
    }
  };
  $('#recover').onclick=()=>confirmRestore(records[pos],dir,sourceId);
}
function confirmRestore(item,dir,sourceId) {
  let target=null;
  showDialog('恢复到新目录',
    '<p class="select bold">'+display(item.name)+'</p>'+
    '<p>'+display(item.groups.join('　'))+'　·　解压后 '+bytes(item.expandedBytes)+'</p>'+
    '<h4>恢复位置</h4><div class="edit-row"><span id="restore-path" class="select detail-path">'+display(dir)+'</span>'+
    '<button id="restore-choose">更改…</button></div>'+
    '<p>校验 '+count(item.files)+' 个文件后，在这里新建文件夹。不会覆盖现有会话或配置。</p>'+settingMessage(),
    '<button id="restore-cancel">取消</button><button class="primary" id="restore-confirm">恢复副本</button>','#restore-cancel');
  $('#restore-choose').onclick=async()=>{
    $('#form-error').hidden=true;
    const choice=await pickBackupFolder('restore');
    if(choice){
      target=choice;
      $('#restore-path').textContent=choice.path;
    }
  };
  $('#restore-cancel').onclick=()=>showHistory(item.name,sourceId);
  $('#restore-confirm').onclick=async ()=>{
    try {
      const data=await work('正在校验并恢复副本…','现有会话和配置不会更改。',()=>
        invoke('inspect_backup',{name:item.name,token:item.token,recover:true,sourceId,destinationId:target?.id??null}));
      showDialog('已恢复副本',
        '<div class="outcome ok">'+icon('success',22)+'<h3>'+count(data.files)+' 个文件已恢复，合计 '+bytes(data.bytes)+'</h3></div>'+
        '<dl><dt>恢复位置</dt><dd>'+display(data.recoveredDir)+'</dd><dt>应用默认目录</dt><dd>'+display(data.sourceRoot)+'</dd></dl>'+
        '<p>副本不会自动导入应用。如需手动迁移，请先退出应用并备份当前数据，再对照目录选择所需文件。</p>'+settingMessage(),
        '<button id="restore-back">备份记录</button><span class="spacer"></span><button data-close>关闭</button>'+
        '<button id="open-restored" class="primary">打开恢复目录</button>','#open-restored','recovered');
      $('#open-restored').onclick=()=>openFolder(data.recoveredDir);
      $('#restore-back').onclick=()=>showHistory(item.name,sourceId);
    } catch(error){inlineError(error);}
  };
}
