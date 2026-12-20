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
    let savedSkipCache=false;
    try { savedSkipCache=localStorage.getItem('aicleaner.skipCacheBackup')==='1'; } catch {}
    ui.preview={app,result,selected,afterUninstall,catFilter:'all',originOnly:false,searchQuery:'',sortBySize:false,
      skipBackupForCaches:inApp&&savedSkipCache,focusedItemId:null};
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
  const {result,catFilter,originOnly,searchQuery,sortBySize}=ui.preview;
  const q=(searchQuery||'').normalize('NFKC').trim().toLowerCase();
  const list=result.items.filter(i=>{
    if (result.inApp) {
      if (!matchesFilter(i,catFilter)) return false;
      if (originOnly && !i.lineageTag) return false;
    }
    if (q) {
      const hay=[i.title,i.subtitle,i.path,i.owner,i.lineageDetail].filter(Boolean).join(' ').normalize('NFKC').toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });
  if (sortBySize) {
    return [...list].sort((a,b)=>(b.size-a.size)||(a.path||'').localeCompare(b.path||''));
  }
  return list;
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
  if (!result.inApp && result.items.length < 6) {
    box.hidden=true;
    box.innerHTML='';
    return;
  }
  const activeEl=document.activeElement;
  const keepSearchFocus=activeEl?.id==='preview-search';
  const selStart=keepSearchFocus?activeEl.selectionStart:null;
  const selEnd=keepSearchFocus?activeEl.selectionEnd:null;

  const inTab=i=>matchesFilter(i,p.catFilter);
  const originCount=result.inApp ? result.items.filter(i=>inTab(i)&&i.lineageTag).length : 0;
  if (!originCount) p.originOnly=false;
  const tabs=result.inApp ? IN_APP_TABS.map(([id,label])=>{
    const cnt=id==='all'?result.items.length:result.items.filter(i=>matchesFilter(i,id)).length;
    if (id!=='all' && !cnt) return '';
    return '<button type="button" data-pfilter="'+id+'" aria-pressed="'+(p.catFilter===id)+'">'+label+' '+count(cnt)+'</button>';
  }).join('') : '';
  const origin=originCount ? '<button type="button" class="origin-toggle" data-origin-toggle aria-pressed="'+
    p.originOnly+'" title="只显示软链、拷贝副本或已卸载应用的残留">仅看拷贝/软链/残留 '+count(originCount)+'</button>' : '';
  const hasCaches=result.inApp && result.items.some(i=>i.selectable && (i.category==='cache'||i.category==='runtime'));
  const tools='<div class="preview-tools">'+
    '<input type="search" id="preview-search" class="preview-search" placeholder="筛选标题、路径或归属…" aria-label="筛选预览项目" spellcheck="false" autocomplete="off" value="'+esc(p.searchQuery||'')+'">'+
    '<button type="button" data-sort-size aria-pressed="'+Boolean(p.sortBySize)+'" title="按体积从大到小排序">按体积排序</button>'+
    (hasCaches?'<button type="button" data-pick-caches title="只勾选安全缓存与运行时">只选缓存</button>':'')+
    (result.planId&&!result.backupOnly?'<button type="button" data-clear-sel title="清空全部勾选">清空</button>':'')+
    '</div>';
  box.hidden=false;
  box.innerHTML=tabs+origin+tools;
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
  const sortBtn=$('[data-sort-size]',box);
  if (sortBtn) sortBtn.onclick=()=>{
    p.sortBySize=!p.sortBySize;
    renderPreview();
  };
  const pickCaches=$('[data-pick-caches]',box);
  if (pickCaches) pickCaches.onclick=()=>{
    p.selected.clear();
    for (const item of result.items) {
      if (item.selectable && (item.category==='cache'||item.category==='runtime')) p.selected.add(item.id);
    }
    renderPreview();
  };
  const clearSel=$('[data-clear-sel]',box);
  if (clearSel) clearSel.onclick=()=>{
    p.selected.clear();
    renderPreview();
  };
  const searchInput=$('#preview-search',box);
  if (searchInput) {
    searchInput.oninput=e=>{
      p.searchQuery=e.target.value;
      renderPreviewRowsOnly();
    };
    if (keepSearchFocus) {
      searchInput.focus();
      if (selStart!==null) searchInput.setSelectionRange(selStart,selEnd);
    }
  }
}
function renderPreviewRowsOnly() {
  const {result:r,selected,focusedItemId}=ui.preview;
  const only=r.backupOnly;
  const inApp=Boolean(r.inApp);
  const shown=visibleItems();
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
  refreshSelection();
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
      try { localStorage.setItem('aicleaner.skipCacheBackup', ui.preview.skipBackupForCaches?'1':'0'); } catch {}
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
  const selectedSessions=chosen.filter(i=>i.category==='session');
  const exportBtn=$('#export-md');
  if (exportBtn) {
    exportBtn.hidden=!(r.inApp && r.planId && selectedSessions.length);
    exportBtn.textContent='导出 '+selectedSessions.length+' 条会话为 Markdown…';
  }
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
  const {app,result,afterUninstall,globalCaches,orphanProfile}=ui.preview;
  if (globalCaches) return openGlobalCachePreview();
  if (orphanProfile) return openOrphanPreview(orphanProfile, app.name);
  return showPreview(app,result.backupOnly,afterUninstall);
}
async function exportSelectedMarkdown() {
  const {result:r,selected}=ui.preview||{};
  if (ui.busy || !r?.planId || !r.inApp) return;
  const sessionIds=r.items.filter(i=>selected.has(i.id)&&i.category==='session').map(i=>i.id);
  if (!sessionIds.length) return;
  let target=null;
  showDialog('导出会话为可读 Markdown',
    '<p>将已勾选的 <b>'+count(sessionIds.length)+' 条会话</b> 提取为带标题与目录索引（<code>INDEX.md</code>）的 Markdown 文件，方便归档至 Obsidian 等知识库。<b>原文件不会修改或删除。</b></p>'+
    '<h4>导出位置</h4><div class="edit-row"><span id="md-export-path" class="select detail-path">'+display(r.backupDir)+'</span>'+
    '<button id="md-export-choose">更改…</button></div>'+settingMessage(),
    '<button data-close>取消</button><span class="spacer"></span><button class="primary" id="md-export-go">开始导出</button>','#md-export-go');
  $('#md-export-choose').onclick=async()=>{
    $('#form-error').hidden=true;
    const choice=await pickBackupFolder('restore');
    if (choice) {
      target=choice;
      $('#md-export-path').textContent=choice.path;
    }
  };
  $('#md-export-go').onclick=async()=>{
    $('#form-error').hidden=true;
    try {
      const report=await work('正在导出 Markdown…','只读提取会话文本并生成索引，不修改原文件。',()=>
        invoke('export_in_app_markdown',{planId:r.planId,itemIds:sessionIds,destinationId:target?.id??null}));
      showDialog('Markdown 导出完成',
        '<div class="outcome ok">'+icon('success',22)+'<h3>已导出 '+count(report.exportedCount)+' 条会话，合计 '+bytes(report.totalBytes)+'</h3></div>'+
        '<dl><dt>输出目录</dt><dd class="select">'+display(report.outputDir)+'</dd><dt>目录索引</dt><dd class="select">'+display(report.indexFile)+'</dd></dl>'+
        '<p class="note">原会话文件未修改。如需释放空间，关闭此窗口后直接点击“备份并清理”即可。</p>'+settingMessage(),
        '<button data-close>关闭</button><button class="primary" id="md-open-dir">打开导出目录</button>','#md-open-dir','recovered');
      $('#md-open-dir').onclick=()=>openFolder(report.outputDir);
    } catch (error) { inlineError(error); }
  };
}
async function openGlobalCachePreview() {
  if (ui.busy) return;
  try {
    const result=await work('正在汇总全机安全缓存…','只收集已安装 AI 应用的缓存与运行时文件，不含会话、配置或代码仓。',()=>
      invoke('scan_global_safe_caches'));
    const app={id:'global-safe-caches',name:'全部 AI 应用 · 安全缓存',installType:'全机 AI 生态',kind:'app',aiProfile:'ai-ecosystem'};
    const selected=new Set(result.items.filter(item=>item.selectable&&item.defaultSelected).map(item=>item.id));
    let savedSkipCache=false;
    try { savedSkipCache=localStorage.getItem('aicleaner.skipCacheBackup')==='1'; } catch {}
    ui.preview={app,result,selected,afterUninstall:false,globalCaches:true,catFilter:'all',originOnly:false,searchQuery:'',sortBySize:true,
      skipBackupForCaches:savedSkipCache,focusedItemId:null};
    renderPreview();
    go('preview');
    $('#cancel-preview').focus();
    $('.file-list').scrollTop=0;
  } catch (error) {
    showError('无法汇总全机安全缓存',error);
  }
}
async function openOrphanPreview(profile, name) {
  if (ui.busy) return;
  try {
    const result=await work('正在扫描孤儿残留 · '+name+'…','尚未写入或删除任何文件。',()=>
      invoke('scan_orphan_profile',{profile}));
    const app={id:'orphan|'+profile,name:name+'（已卸载残留）',installType:'孤儿残留',kind:'app',aiProfile:profile};
    const selected=new Set(result.items.filter(item=>item.selectable&&item.defaultSelected).map(item=>item.id));
    ui.preview={app,result,selected,afterUninstall:true,orphanProfile:profile,catFilter:'all',originOnly:false,searchQuery:'',sortBySize:false,
      skipBackupForCaches:false,focusedItemId:null};
    renderPreview();
    go('preview');
    $('#cancel-preview').focus();
    $('.file-list').scrollTop=0;
  } catch (error) {
    showError('无法扫描孤儿残留',error);
  }
}
async function showAudit(initialTab='apps') {
  if (ui.busy || ui.loading || ui.view!=='list') return;
  let report;
  try {
    report=await work('正在执行全机 AI 生态体检…','并行盘点已安装 AI 应用的缓存、会话、拷贝微签及已卸载孤儿残留（只读）。',()=>
      invoke('audit_ecosystem'));
  } catch (error) {
    showError('AI 生态体检未完成',error);
    return;
  }

  let activeTab=initialTab;
  let modelsData=null;
  let sharedData=null;
  const selectedModels=new Set();

  function renderAppsTab() {
    const kpis='<div class="audit-kpis">'+
      '<div class="audit-kpi accent"><span class="audit-kpi-val">'+bytes(report.totalCacheBytes)+'</span><span class="audit-kpi-lbl">可释放安全缓存（'+count(report.totalCacheItems)+' 项）</span></div>'+
      '<div class="audit-kpi"><span class="audit-kpi-val">'+bytes(report.totalSessionBytes)+'</span><span class="audit-kpi-lbl">历史会话占用（'+count(report.totalSessionItems)+' 项）</span></div>'+
      '<div class="audit-kpi '+(report.orphanCount?'warn':'')+'"><span class="audit-kpi-val">'+count(report.orphanCount)+' 款</span><span class="audit-kpi-lbl">已卸载孤儿残留（'+bytes(report.totalOrphanBytes)+'）</span></div>'+
      '<div class="audit-kpi"><span class="audit-kpi-val">'+count(report.totalLineageItems)+' 项</span><span class="audit-kpi-lbl">拷贝 / 软链 / 残留微签</span></div>'+
      '</div>';
    const appRows=report.apps.length
      ? report.apps.map(row=>
          '<tr><td><b>'+display(row.name)+'</b><span class="note"> · '+display(row.installType)+'</span></td>'+
          '<td class="num">'+bytes(row.cacheBytes)+'</td>'+
          '<td class="num">'+bytes(row.sessionBytes)+'</td>'+
          '<td class="num">'+(row.lineageItems?count(row.lineageItems)+' 项':'—')+'</td>'+
          '<td class="center"><button type="button" class="audit-act" data-audit-app="'+esc(row.appId)+'">清理…</button></td></tr>'
        ).join('')
      : '<tr><td colspan="5" class="note">暂未检测到已安装的 AI 应用。</td></tr>';
    const orphanSection=report.orphans.length
      ? '<h4>已卸载应用的孤儿残留</h4><div class="table-wrap audit-table"><table><thead><tr><th>应用</th><th class="num" style="width:70px">残留项</th><th class="num" style="width:92px">大小</th><th style="width:84px"></th></tr></thead><tbody>'+
        report.orphans.map(o=>
          '<tr><td><b>'+display(o.name)+'</b><div class="item-sub clip" title="'+display((o.samplePaths||[]).join('\n'))+'">'+display((o.samplePaths||[])[0]||'')+'</div></td>'+
          '<td class="num">'+count(o.itemCount)+'</td><td class="num">'+bytes(o.totalBytes)+'</td>'+
          '<td class="center"><button type="button" class="audit-act" data-audit-orphan="'+esc(o.profile)+'" data-audit-name="'+esc(o.name)+'">扫描…</button></td></tr>'
        ).join('')+'</tbody></table></div>'
      : '<p class="note">未发现已知已卸载 AI 应用的孤儿残留目录。</p>';
    return kpis+
      '<p class="note">共并行扫描 '+count(report.scannedApps)+' 款已安装 AI 应用（耗时 '+report.durationMs+' ms），仅只读体检，尚未修改任何文件。</p>'+
      '<h4>已安装 AI 应用占用分布</h4>'+
      '<div class="table-wrap audit-table"><table><thead><tr><th>应用</th><th class="num" style="width:92px">安全缓存</th><th class="num" style="width:92px">历史会话</th><th class="num" style="width:76px">微签</th><th style="width:76px"></th></tr></thead><tbody>'+appRows+'</tbody></table></div>'+
      orphanSection;
  }

  function renderModelsTab() {
    if (!modelsData) return '<p class="note">正在扫描 Ollama、LM Studio、HuggingFace、Jan、AnythingLLM 与 ModelScope 本地权重…</p>';
    const m=modelsData;
    const rows=m.models.length
      ? m.models.map(item=>
          '<tr><td class="center"><input type="checkbox" data-model-path="'+esc(item.path)+'" '+(selectedModels.has(item.path)?'checked ':'')+'></td>'+
          '<td><b>'+display(item.name)+'</b>'+(item.quantization?' <span class="lineage-pill copied">'+display(item.quantization)+'</span>':'')+
          '<div class="item-sub clip" title="'+display(item.path)+'">'+display(item.provider)+' · '+display(item.detail)+'</div></td>'+
          '<td class="num">'+bytes(item.sizeBytes)+'</td>'+
          '<td class="num">'+(item.modifiedTs?shortDate(item.modifiedTs*1000):'—')+'</td></tr>'
        ).join('')
      : '<tr><td colspan="4" class="note">未在本机常见目录发现本地大模型权重文件（Ollama / LM Studio / HuggingFace / Jan / ModelScope）。</td></tr>';
    return '<div class="audit-kpis" style="grid-template-columns:repeat(2,minmax(0,1fr))">'+
      '<div class="audit-kpi accent"><span class="audit-kpi-val">'+bytes(m.totalBytes)+'</span><span class="audit-kpi-lbl">本机模型权重总占用（'+count(m.totalModels)+' 个）</span></div>'+
      '<div class="audit-kpi"><span class="audit-kpi-val">'+count(Object.keys(m.providers||{}).length)+' 个来源</span><span class="audit-kpi-lbl">耗时 '+m.durationMs+' ms · 模型释放跳过 ZIP 直接删除，Ollama 共享层自动保护</span></div>'+
      '</div>'+
      '<div class="table-wrap audit-table" style="max-height:245px"><table><thead><tr><th style="width:36px"></th><th>模型名称 / 来源</th><th class="num" style="width:92px">体积</th><th class="num" style="width:86px">修改日期</th></tr></thead><tbody>'+rows+'</tbody></table></div>'+
      (m.models.length?'<div class="edit-row" style="margin-top:10px"><span class="note" id="models-sel-note">勾选不再使用的模型权重直接释放磁盘空间（可从原仓库重新拉取）。</span><button type="button" class="danger" id="btn-del-models" disabled>释放所选模型</button></div>':'');
  }

  function renderSharedTab() {
    if (!sharedData) return '<p class="note">正在体检 ~/.agents、~/.claude、~/.codex、~/.gemini、~/.cursor 共享层…</p>';
    const s=sharedData;
    const kpis='<div class="audit-kpis">'+
      '<div class="audit-kpi"><span class="audit-kpi-val">'+count(s.totalSkills)+'</span><span class="audit-kpi-lbl">已扫描技能（'+count(s.scannedRoots)+' 个目录）</span></div>'+
      '<div class="audit-kpi '+(s.danglingLinks.length?'warn':'')+'"><span class="audit-kpi-val">'+count(s.danglingLinks.length)+'</span><span class="audit-kpi-lbl">失效断链</span></div>'+
      '<div class="audit-kpi '+(s.duplicateSkills.length?'accent':'')+'"><span class="audit-kpi-val">'+count(s.duplicateSkills.length)+'</span><span class="audit-kpi-lbl">可无损去重副本（'+bytes(s.reclaimableBytes)+'）</span></div>'+
      '<div class="audit-kpi '+(s.deadConfigRefs.length?'warn':'')+'"><span class="audit-kpi-val">'+count(s.deadConfigRefs.length)+'</span><span class="audit-kpi-lbl">Hook / MCP 失效路径</span></div>'+
      '</div>';
    const dupBlock=s.duplicateSkills.length
      ? '<h4>字节级完全一致的重复技能副本（可无损转为软链）</h4><div class="table-wrap audit-table"><table><thead><tr><th>技能 / 副本路径</th><th>保留源</th><th class="num" style="width:76px">可省</th><th style="width:92px"></th></tr></thead><tbody>'+
        s.duplicateSkills.map(d=>
          '<tr><td><b>'+display(d.skillName)+'</b><div class="item-sub clip" title="'+display(d.duplicatePath)+'">'+display(d.duplicateAgent)+' · '+display(d.duplicatePath)+'</div></td>'+
          '<td><span class="note">'+display(d.canonicalAgent)+'</span></td>'+
          '<td class="num">'+bytes(d.reclaimableBytes)+'</td>'+
          '<td class="center"><button type="button" class="audit-act" data-dedup-dup="'+esc(d.duplicatePath)+'" data-dedup-canon="'+esc(d.canonicalPath)+'">去重为软链</button></td></tr>'
        ).join('')+'</tbody></table></div>'
      : '';
    const linkBlock=s.danglingLinks.length
      ? '<div class="edit-row" style="margin-top:10px"><h4>失效软链（目标已不存在）</h4><button type="button" id="btn-clean-links" class="audit-act">清理全部 '+count(s.danglingLinks.length)+' 条断链</button></div>'+
        '<div class="table-wrap audit-table"><table><tbody>'+
        s.danglingLinks.map(l=>'<tr><td><b>'+display(l.name)+'</b> <span class="note">('+display(l.agent)+')</span><div class="item-sub clip">'+display(l.path)+' → '+display(l.target)+'</div></td></tr>').join('')+
        '</tbody></table></div>'
      : '';
    const deadBlock=s.deadConfigRefs.length
      ? '<h4>Hook / MCP 配置中的失效绝对路径（只读提示）</h4><div class="table-wrap audit-table"><table><thead><tr><th>配置文件 / 字段</th><th>缺失路径</th></tr></thead><tbody>'+
        s.deadConfigRefs.map(r=>'<tr><td><b>'+display(r.configAgent)+'</b><div class="item-sub clip">'+display(r.keyHint)+'</div></td><td><div class="item-sub clip select" title="'+display(r.missingPath)+'">'+display(r.missingPath)+'</div></td></tr>').join('')+
        '</tbody></table></div>'
      : '';
    const allClean=!s.duplicateSkills.length && !s.danglingLinks.length && !s.deadConfigRefs.length
      ? '<p class="ok" style="margin-top:10px">共享层很干净：未发现失效断链、重复技能副本或失效 Hook/MCP 路径。</p>' : '';
    return kpis+dupBlock+linkBlock+deadBlock+allClean;
  }

  function paintAuditBody() {
    const body=$('#audit-tab-body');
    if (!body) return;
    for (const btn of $$('[data-audit-tab]')) {
      btn.setAttribute('aria-pressed',String(btn.dataset.auditTab===activeTab));
    }
    $('#form-error').hidden=true;
    if (activeTab==='apps') {
      body.innerHTML=renderAppsTab();
      for (const btn of $$('[data-audit-app]',body)) {
        btn.onclick=()=>{
          const appId=btn.dataset.auditApp;
          const app=ui.apps.find(a=>a.id===appId);
          popup.close();
          if (app) { ui.selected=app.id; renderList(); showPreview(app,false); }
        };
      }
      for (const btn of $$('[data-audit-orphan]',body)) {
        btn.onclick=()=>{
          const profile=btn.dataset.auditOrphan;
          const name=btn.dataset.auditName || profile;
          popup.close();
          openOrphanPreview(profile,name);
        };
      }
    } else if (activeTab==='models') {
      body.innerHTML=renderModelsTab();
      const syncModelBtn=()=>{
        const btn=$('#btn-del-models',body);
        if (!btn) return;
        const chosen=(modelsData?.models||[]).filter(m=>selectedModels.has(m.path));
        const total=chosen.reduce((s,m)=>s+m.sizeBytes,0);
        btn.disabled=!chosen.length;
        btn.textContent=chosen.length?'直接释放 '+chosen.length+' 个模型 ('+bytes(total)+')':'释放所选模型';
      };
      for (const cb of $$('input[data-model-path]',body)) {
        cb.onchange=()=>{
          if (cb.checked) selectedModels.add(cb.dataset.modelPath);
          else selectedModels.delete(cb.dataset.modelPath);
          syncModelBtn();
        };
      }
      syncModelBtn();
      const delBtn=$('#btn-del-models',body);
      if (delBtn) delBtn.onclick=async()=>{
        const paths=[...selectedModels];
        if (!paths.length) return;
        try {
          const res=await work('正在释放本地模型权重…','直接移除所选模型文件（保留 Ollama 共享基础层）。',()=>
            invoke('delete_local_models',{paths}));
          selectedModels.clear();
          modelsData=await invoke('scan_local_models');
          paintAuditBody();
          if (res.failed?.length) inlineError('部分项未删除：'+res.failed.join('；'));
        } catch (error) { inlineError(error); }
      };
    } else if (activeTab==='shared') {
      body.innerHTML=renderSharedTab();
      const cleanLinks=$('#btn-clean-links',body);
      if (cleanLinks) cleanLinks.onclick=async()=>{
        try {
          const paths=(sharedData?.danglingLinks||[]).map(l=>l.path);
          await work('正在清理失效软链…','仅解除指向不存在目标的断链。',()=>invoke('clean_dangling_symlinks',{paths}));
          sharedData=await invoke('scan_shared_layer');
          paintAuditBody();
        } catch (error) { inlineError(error); }
      };
      for (const btn of $$('[data-dedup-dup]',body)) {
        btn.onclick=async()=>{
          try {
            await work('正在无损去重技能副本…','再次校验字节级 SHA-256 一致后替换为软链。',()=>
              invoke('deduplicate_skill_copy',{duplicatePath:btn.dataset.dedupDup,canonicalPath:btn.dataset.dedupCanon}));
            sharedData=await invoke('scan_shared_layer');
            paintAuditBody();
          } catch (error) { inlineError(error); }
        };
      }
    }
  }

  async function switchAuditTab(tab) {
    activeTab=tab;
    paintAuditBody();
    if (tab==='models' && !modelsData) {
      try { modelsData=await invoke('scan_local_models'); }
      catch (error) { inlineError(error); return; }
      if (activeTab==='models') paintAuditBody();
    } else if (tab==='shared' && !sharedData) {
      try { sharedData=await invoke('scan_shared_layer'); }
      catch (error) { inlineError(error); return; }
      if (activeTab==='shared') paintAuditBody();
    }
  }

  showDialog('全机 AI 生态体检',
    '<div class="preview-filters audit-tabs" role="tablist" aria-label="体检维度">'+
    '<button type="button" data-audit-tab="apps" aria-pressed="true">应用与孤儿 ('+count(report.scannedApps)+')</button>'+
    '<button type="button" data-audit-tab="models" aria-pressed="false">本地大模型权重</button>'+
    '<button type="button" data-audit-tab="shared" aria-pressed="false">Skills / MCP / Hooks</button>'+
    '</div>'+
    '<div id="audit-tab-body"></div>'+settingMessage(),
    '<button id="audit-refresh">'+icon('refresh',15)+'重新体检</button><span class="spacer"></span>'+
    (report.totalCacheItems?'<button id="audit-sweep" class="primary">预览全部安全缓存…</button>':'')+
    '<button id="audit-close" data-close>关闭</button>',
    report.totalCacheItems?'#audit-sweep':'#audit-close','history');

  for (const btn of $$('[data-audit-tab]')) {
    btn.onclick=()=>switchAuditTab(btn.dataset.auditTab);
  }
  $('#audit-refresh').onclick=()=>{ const t=activeTab; popup.close(); showAudit(t); };
  if ($('#audit-sweep')) {
    $('#audit-sweep').onclick=()=>{ popup.close(); openGlobalCachePreview(); };
  }
  switchAuditTab(activeTab);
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
if ($('#export-md')) $('#export-md').onclick=exportSelectedMarkdown;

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
    '<button id="verify">校验</button><button id="recover" class="primary">查看与恢复…</button><button id="history-close" data-close>关闭</button>',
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
  let inPlace=false;
  let currentFilter='';
  let matchedCount=item.files;
  let loadTimer=0;
  const canInPlace=(item.schema||1)===2;

  showDialog('查看与恢复备份',
    '<p class="select bold">'+display(item.name)+'</p>'+
    '<p class="note">'+display(item.groups.join('　'))+'　·　解压后 '+bytes(item.expandedBytes)+
    (canInPlace?'　·　支持原位安全恢复':'')+'</p>'+
    '<h4>筛选归档条目（留空恢复全部）</h4>'+
    '<div class="edit-row"><input id="restore-filter" type="text" placeholder="按文件名或原路径过滤，例如 hooks.json、会话 ID…" spellcheck="false" autocomplete="off">'+
    '<span id="restore-match-stat" class="note">正在读取清单…</span></div>'+
    '<div id="restore-entries" class="restore-entries table-wrap"><table><thead><tr><th>归档条目 / 原路径</th><th class="num" style="width:86px">大小</th></tr></thead><tbody id="restore-entry-rows"></tbody></table></div>'+
    '<h4>恢复方式</h4>'+
    '<div class="restore-modes" role="radiogroup" aria-label="恢复方式">'+
    '<label class="restore-mode-opt"><input type="radio" name="restore-mode" value="copy" checked> <span><b>恢复到新目录（推荐）</b><span class="note">先全量校验 SHA-256，再解压到新文件夹，不覆盖现有文件。</span></span></label>'+
    (canInPlace
      ? '<label class="restore-mode-opt"><input type="radio" name="restore-mode" value="inplace"> <span><b>原位安全恢复</b><span class="note">写回原路径，覆盖前自动把旧文件改名为 .pre-restore 备份。</span></span></label>'
      : '')+
    '</div>'+
    '<div id="restore-dest-wrap"><h4>恢复位置</h4><div class="edit-row"><span id="restore-path" class="select detail-path">'+display(dir)+'</span>'+
    '<button id="restore-choose">更改…</button></div></div>'+
    '<div id="restore-inplace-confirm-wrap" hidden><label class="inapp-cache-opt"><input type="checkbox" id="restore-inplace-ack"> 我已关闭对应应用，确认将匹配文件原位写回原路径（覆盖前会自动留存 .pre-restore 备份）</label></div>'+
    settingMessage(),
    '<button id="restore-cancel">返回</button><span class="spacer"></span><button class="primary" id="restore-confirm">恢复副本</button>','#restore-filter','history');

  function syncConfirmButton() {
    const btn=$('#restore-confirm');
    if (!btn) return;
    btn.textContent=inPlace?'执行原位恢复':'恢复副本';
    btn.disabled=matchedCount===0 || (inPlace && !$('#restore-inplace-ack')?.checked);
  }

  async function refreshEntries(query) {
    currentFilter=(query||'').trim();
    const stat=$('#restore-match-stat');
    const tbody=$('#restore-entry-rows');
    if (!stat || !tbody) return;
    try {
      const data=await invoke('list_backup_entries',{name:item.name,token:item.token,sourceId,filter:currentFilter||null});
      matchedCount=data.matched;
      stat.textContent=currentFilter
        ? '匹配 '+count(data.matched)+' / '+count(data.total)+' 项 · '+bytes(data.matchedBytes)
        : '共 '+count(data.total)+' 项 · '+bytes(data.matchedBytes);
      if (!data.entries.length) {
        tbody.innerHTML='<tr><td colspan="2" class="note">没有匹配的归档条目。</td></tr>';
      } else {
        tbody.innerHTML=data.entries.map(e=>{
          const primary=e.originalPath || e.entry;
          return '<tr><td><div class="clip" title="'+display(primary)+'">'+display(primary)+'</div></td><td class="num">'+bytes(e.size)+'</td></tr>';
        }).join('')+(data.matched>data.entries.length
          ? '<tr><td colspan="2" class="note">仅预览前 '+count(data.entries.length)+' 项，恢复将覆盖全部 '+count(data.matched)+' 项匹配文件。</td></tr>'
          : '');
      }
      syncConfirmButton();
    } catch (error) {
      matchedCount=0;
      stat.textContent='读取失败';
      inlineError(error);
      syncConfirmButton();
    }
  }
  refreshEntries('');

  $('#restore-filter').oninput=event=>{
    clearTimeout(loadTimer);
    const val=event.target.value;
    loadTimer=setTimeout(()=>refreshEntries(val),160);
  };
  for (const radio of $$('input[name="restore-mode"]')) {
    radio.onchange=()=>{
      inPlace=radio.value==='inplace';
      $('#restore-dest-wrap').hidden=inPlace;
      $('#restore-inplace-confirm-wrap').hidden=!inPlace;
      syncConfirmButton();
    };
  }
  if ($('#restore-inplace-ack')) {
    $('#restore-inplace-ack').onchange=syncConfirmButton;
  }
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
    $('#form-error').hidden=true;
    try {
      const hasCustom=inPlace || Boolean(currentFilter);
      if (!hasCustom) {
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
        return;
      }
      const report=await work(
        inPlace?'正在校验并执行原位恢复…':'正在校验并按条件恢复副本…',
        inPlace?'先全量校验 SHA-256，覆盖前自动生成 .pre-restore 防误删备份。':'先全量校验 SHA-256，仅解压匹配条目到新目录。',
        ()=>invoke('restore_backup',{
          name:item.name,
          token:item.token,
          sourceId,
          destinationId:inPlace?null:(target?.id??null),
          filter:currentFilter||null,
          inPlace,
        })
      );
      const preList=report.backupsCreated?.length
        ? '<details open><summary>已自动留存 '+count(report.backupsCreated.length)+' 个覆盖前备份（.pre-restore）</summary><div class="retained select">'+
          report.backupsCreated.map(p=>'<div>'+display(p)+'</div>').join('')+'</div></details>'
        : '';
      showDialog(inPlace?'原位恢复已完成':'已按条件恢复副本',
        '<div class="outcome ok">'+icon('success',22)+'<h3>已恢复 '+count(report.restoredFiles)+' 个文件，合计 '+bytes(report.restoredBytes)+'</h3></div>'+
        '<dl><dt>全量校验</dt><dd>'+count(report.verifiedFiles)+' 个归档文件 SHA-256 全部通过</dd>'+
        (report.targetDir?'<dt>恢复位置</dt><dd>'+display(report.targetDir)+'</dd>':'<dt>恢复方式</dt><dd>原位写回原路径</dd>')+
        (report.skippedFiles?.length?'<dt>未匹配跳过</dt><dd>'+count(report.skippedFiles.length)+' 个文件</dd>':'')+'</dl>'+
        preList+settingMessage(),
        '<button id="restore-back">备份记录</button><span class="spacer"></span><button data-close>关闭</button>'+
        (report.targetDir?'<button id="open-restored" class="primary">打开恢复目录</button>':''),
        report.targetDir?'#open-restored':'#restore-back','recovered');
      if (report.targetDir) $('#open-restored').onclick=()=>openFolder(report.targetDir);
      $('#restore-back').onclick=()=>showHistory(item.name,sourceId);
    } catch(error){inlineError(error);}
  };
}
