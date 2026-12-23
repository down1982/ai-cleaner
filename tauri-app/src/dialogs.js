'use strict';

function ruleLabel(status, detail=false) {
  if (!status?.revision) {
    const expired = status?.expiresAt && status.expiresAt * 1000 < Date.now();
    return detail ? (expired ? '缓存签名已到期，使用内置规则' : '正在使用内置规则，断网可用') : '内置规则';
  }
  return detail ? '签名已验证  ·  修订 '+status.revision+'  ·  有效至 '+shortDate(status.expiresAt*1000,true)
    : '已验签  ·  规则修订 '+status.revision;
}
function paintRules(status) {
  ui.rules=status;
  $('#st-rules').textContent=ruleLabel(status);
  if ($('#rule-detail')) $('#rule-detail').textContent=ruleLabel(status,true);
}
async function refreshRules() {
  try { paintRules(await invoke('rule_status')); } catch { paintRules(null); }
}
async function updateRules() {
  const message = $('#check-message');
  message.textContent='';
  message.classList.remove('error');
  try {
    const status=await work('正在检查识别规则…','通过 HTTPS 获取清单，并在本机验证签名。',()=>invoke('check_rules'));
    const changed=ui.rules?.revision!==status.revision;
    paintRules(status);
    message.textContent='检查完成。';
    if (changed) requestReload();
  } catch (error) {
    message.classList.add('error');
    message.textContent='更新未完成。'+errorText(error)+' 仍可使用本地规则。';
    await refreshRules();
  }
}
async function settings() {
  if (ui.view!=='list'||ui.busy||popup.open||!ui.config) return;
  const cfg=ui.config;
  let helper=null;
  if (IS_MAC) {
    try { helper=await invoke('helper_status'); } catch { helper=null; }
    if (ui.view!=='list'||ui.busy||popup.open||cfg!==ui.config) return;
  }
  const helperSection=helper && !helper.authorized ?
    '<fieldset><legend>系统目录清理授权（仅需一次）</legend>'+
    '<div class="rule-actions"><span id="helper-detail">'+esc(helper.message)+'</span><button id="install-helper">完成授权…</button></div>'+
    '<p class="note">安装时授权一次后，后续卸载 /Applications 权限应用或 /usr/local/bin 软链将直接沿用授权。</p></fieldset>' :
    helper && helper.installed ?
    '<fieldset><legend>系统目录清理授权</legend><p class="note">'+esc(helper.message)+'</p></fieldset>' : '';
  showDialog('设置',
    '<fieldset><legend>备份位置</legend>'+
    '<div class="edit-row"><input id="backup-dir" aria-label="备份目录" spellcheck="false" value="'+esc(cfg.backupDir)+'">'+
    '<button id="pick-dir">浏览…</button></div>'+
    '<p class="note">请使用本地文件夹。查看以前的 ZIP，请在“备份记录”中选择“其他目录…”。</p>'+
    '<p class="note">ZIP 未加密，可能包含对话和配置中的敏感信息。建议避开共享或同步目录。</p></fieldset>'+
    '<fieldset><legend>预览范围</legend>'+
    '<label><input type="checkbox" id="scan-hidden" '+(cfg.scanHidden?'checked':'')+'> 查找应用数据目录中的同名文件夹（只读）</label></fieldset>'+
    helperSection+
    '<fieldset><legend>AI 应用识别规则</legend>'+
    '<label><input type="checkbox" id="auto-update" '+(cfg.autoUpdateRules?'checked':'')+'> 启动时及运行期间每小时检查一次签名更新</label>'+
    '<div class="rule-actions"><span id="rule-detail">'+esc(ruleLabel(ui.rules,true))+'</span><button id="check-rules" '+
    (ui.rules?.configured===false?'disabled':'')+'>立即检查</button></div>'+
    '<p class="note">仅请求公共规则清单和规则包，不发送软件列表、文件路径或会话。规则只用于识别应用。</p>'+
    '<div class="note select" id="check-message" role="status"></div></fieldset>'+settingMessage(),
    '<button data-close id="settings-cancel">取消</button><button id="settings-save" class="primary">保存</button>',
    '#backup-dir','settings');
  if (ui.settingsError) inlineError(ui.settingsError);
  if ($('#install-helper')) {
    $('#install-helper').onclick=async () => {
      try {
        const res=await work('正在安装系统授权助手…','请在系统弹窗中输入密码或使用触控 ID（仅需一次）。',()=>invoke('install_helper'));
        if ($('#helper-detail')) $('#helper-detail').textContent=res.message;
        $('#install-helper').disabled=res.authorized;
      } catch(error) { inlineError(error); }
    };
  }
  $('#pick-dir').onclick=async () => {
    try {
      const field=$('#backup-dir');
      const result=await work('选择备份目录','请在系统文件夹选择窗口中选择位置。',()=>invoke('choose_directory'));
      if (result) field.value=result;
      field.focus();
    } catch(error) {inlineError(error);}
  };
  $('#check-rules').onclick=updateRules;
  $('#settings-save').onclick=async () => {
    const config={backupDir:$('#backup-dir').value,scanHidden:$('#scan-hidden').checked,autoUpdateRules:$('#auto-update').checked};
    try {
      ui.config=await work('正在保存设置…','正在检查备份目录。',()=>invoke('save_config',{config}));
      ui.settingsError='';
      popup.close();
      renderStatus();
    } catch(error){ inlineError(error); }
  };
}

function diagnostics() {
  const sources = ui.partial.length ? '未完成 '+ui.partial.join('、') : ui.loading ? '扫描中' : ui.error ? '扫描失败' : '完成';
  return ['AI Cleaner '+ui.version,
    '扫描状态  '+sources, '软件数量  '+ui.apps.length+'    AI 应用  '+ui.apps.filter(a=>a.aiProfile).length+
    '    支持备份  '+ui.apps.filter(a=>a.backupProfile).length,
    '识别规则  '+ruleLabel(ui.rules,true), '规则自动更新  '+(ui.config?.autoUpdateRules?'开':'关'),
    '读取设置  '+(ui.settingsError?'异常':'正常')].join('\r\n');
}
function help() {
  if (ui.busy) return;
  showDialog('使用帮助与关于',
    '<div class="brand"><img src="icon.png" width="36" height="36" alt=""><div><h3>AI Cleaner</h3><div id="product-description">卸载 AI 工具</div>'+
    '<span class="note">版本 '+esc(ui.version)+'</span></div></div>'+
    '<h4>备份与恢复</h4><p>在“备份记录”中可校验 SHA-256、按文件名筛选条目、恢复到新目录，或对 schema 2 归档执行带 .pre-restore 防护的原位恢复。应用内清理支持将选中会话导出为可读 Markdown。</p>'+
    '<h4>AI 体检与快捷操作</h4><p>双击应用或按 Delete 打开卸载确认，Enter 查看详情。AI 体检可查看缓存、模型与残留。'+(typeof IS_MAC!=='undefined'&&IS_MAC?'⌘F 搜索，↑ ↓ 选择，⌘R 刷新。':'Ctrl+F 搜索，↑ ↓ 选择，F5 刷新。')+'</p>'+
    '<h4>数据与隐私</h4><p>ZIP 未加密，只含预览列出的本地文件。软件清单和会话不上传。规则自动更新可在设置中关闭，软件更新需手动检查。</p>'+
    '<details><summary>查看可分享的诊断摘要</summary><textarea id="diag" rows="6" spellcheck="false" aria-label="诊断摘要" readonly>'+
    esc(diagnostics())+'</textarea><div class="edit-row"><span class="note" id="copy-status">仅含版本、计数和状态。请手动说明复现步骤。</span>'+
    '<button id="copy-diag">'+icon('copy',15)+'复制摘要</button></div></details><div id="client-status" role="status" class="note"></div>',
    '<button id="check-client">检查软件更新</button><span class="spacer"></span><button id="help-close" data-close class="primary">关闭</button>','#help-close','help');
  $('#check-client').onclick=checkClientUpdate;
  $('#copy-diag').onclick=async () => {
    const field=$('#diag');
    field.focus();field.select();
    try { await navigator.clipboard.writeText(field.value); $('#copy-status').textContent='已复制诊断摘要。'; }
    catch { $('#copy-status').textContent='按 Ctrl+C 复制摘要。'; }
  };
}


async function checkClientUpdate() {
  if(ui.busy)return;
  const message=$('#client-status');
  message.className='note';
  message.textContent='正在检查软件更新…';
  try {
    const update=await work('正在检查软件更新…','正在请求签名更新清单。',()=>invoke('check_client'));
    if(!update){
      message.textContent='当前已是最新版本。';
      return;
    }
    showDialog('有可用的便携版更新',
      '<div class="outcome"><h3>AI Cleaner '+display(ui.version)+'　→　'+display(update.version)+'</h3></div>'+
      '<p>'+display(update.notes)+'</p>'+
      '<dl><dt>Windows x64</dt><dd>'+bytes(update.bytes)+'　·　'+shortDate(update.publishedAt*1000)+'</dd>'+
      '<dt>更新清单</dt><dd>已验证签名</dd><dt>ZIP 校验值</dt><dd class="select checksum">'+display(update.sha256)+'</dd></dl>'+
      '<p>选择保存位置后，下载并校验 ZIP。当前版本保留，新版需要解压后手动打开。</p>'+settingMessage(),
      '<button id="update-cancel">取消</button><button class="primary" id="update-save">下载 ZIP…</button>','#update-cancel');
    $('#update-cancel').onclick=help;
    $('#update-save').onclick=async()=>{
      $('#form-error').hidden=true;
      try {
        const saved=await work('保存更新包','选择一个文件夹，新版将单独保存。',()=>
          invoke('download_client',{version:update.version,sha256:update.sha256}));
        if(!saved)return;
        showDialog('更新包已保存',
          '<div class="outcome ok">'+icon('success',20)+'<h3>已下载并校验 '+display(update.version)+'</h3></div>'+
          '<p class="select detail-path">'+display(saved)+'</p>'+
          '<p>关闭当前版本，完整解压新 ZIP，再运行其中的 AI-Cleaner.exe。</p>'+settingMessage(),
          '<button data-close>关闭</button><button class="primary" id="update-open">打开下载目录</button>','#update-open');
        $('#update-open').onclick=()=>openFolder(saved);
      }catch(error){inlineError(error);}
    };
  }catch(error){
    message.className='error';
    message.textContent=errorText(error);
  }
}

function scopeRows(entries) {
  return entries.map(item=>{
    const label=item.kind==='keep'?'保留':item.kind==='archive'?'归档后清理':'隔离';
    return '<div class="scope-row"><div class="select">'+display(item.path)+
      '<div class="note">'+display(item.reason)+'</div></div><span class="'+
      (item.kind==='keep'?'protected-text':'')+'">'+label+'</span></div>';
  }).join('');
}

function uninstallReceipt(result) {
  const kept=result.retained.map(([path,reason])=>({path,reason,kind:'keep'}));
  const partial=result.warnings.length>0;
  showDialog(partial?'应用已卸载，部分残留已保留':'卸载完成',
    '<div class="brand">'+icon(partial?'alert':'success',24)+'<h3>'+display(result.appName)+'</h3></div>'+
    '<p>已隔离 '+count(result.isolated)+' 项，停止 '+count(result.stoppedJobs)+' 个启动任务，清理 '+count(result.cleanedFiles)+' 个文件。</p>'+
    (result.backup?'<p class="note">已校验备份　'+display(result.backup.zipName)+'</p>':'')+
    '<p class="note">隔离文件仍占用磁盘空间。可按 manifest.json 记录的原路径找回。</p>'+
    (partial?'<p class="error select">'+result.warnings.map(display).join('<br>')+'</p>':'')+
    (kept.length?'<details><summary>已保留 '+count(kept.length)+' 项</summary><div class="scope-list" tabindex="0">'+scopeRows(kept)+'</div></details>':'')+
    settingMessage(),'<button id="open-quarantine">'+icon('folder')+'打开隔离区</button><span class="spacer"></span>'+
    '<button class="primary" data-close id="oneclick-done">完成</button>','#oneclick-done','oneclick');
  $('#open-quarantine').onclick=()=>openFolder(result.quarantine);
  requestReload();
}

async function askOneClick(app) {
  const params={appId:app.id,actionToken:app.actionToken};
  showDialog('确认卸载',
    '<div class="brand">'+appIcon(app,32)+'<div><h3 class="select">'+display(fullName(app))+'</h3>'+
    '<div class="note select">'+display(app.installLocation)+'</div></div></div>'+
    '<div id="oneclick-status" role="status">正在核对启动项、运行进程和共享依赖…</div>'+
    '<details id="uninstall-scope" hidden><summary>查看处理范围</summary><div class="scope-list" tabindex="0"></div></details>',
    (app.backupProfile?'<button id="backup-first">'+icon('backup')+'先备份…</button>':'')+
    '<span class="spacer"></span><button id="uninstall-cancel" data-close>取消</button>'+
    '<button class="danger" id="uninstall-confirm" disabled>一键卸载</button>','#uninstall-cancel','oneclick');
  const status=$('#oneclick-status'),confirm=$('#uninstall-confirm'),scope=$('#uninstall-scope');
  const backup=$('#backup-first');
  if (backup) {
    backup.disabled=true;
    backup.onclick=()=>{popup.close();showPreview(app,true);};
  }
  try {
    const p=await invoke('one_click_uninstall',{...params,previewToken:null});
    if (!popup.open || !status.isConnected || p.appId!==app.id) return;
    const kept=p.entries.filter(i=>i.kind==='keep');
    const archives=p.entries.filter(i=>i.kind==='archive');
    const n=p.entries.length-kept.length-archives.length;
    status.innerHTML='<p class="oneclick-counts"><b>隔离 '+count(n)+' 项</b><span>归档后清理 '+count(archives.length)+' 项</span>'+
      '<span class="protected-text">保留 '+count(kept.length)+' 项</span></p>'+
      (p.blocked?'<p class="error">'+display(p.blocked)+'</p>':
       '<p>'+(p.running?'将先请求 '+count(p.running)+' 个相关进程退出。':'')+
        '应用和独占组件移入本机隔离区。共享依赖保留。'+(archives.length?'其他专属数据写入未加密 ZIP，校验后清理。':'')+'</p>');
    scope.hidden=false;
    $('.scope-list',scope).innerHTML=scopeRows(p.entries);
    if (!p.token || p.blocked) return;
    confirm.disabled=false;
    confirm.onclick=async()=>{
      confirm.disabled=true;
      popup.close();
      if (!canActOn(app)) return showError('未启动卸载','选择已变化，请刷新后重试。');
      try{
        const result=await work('正在卸载 '+productName(app)+'…','正在重新核对共享依赖并隔离独占组件。',()=>
          invoke('one_click_uninstall',{...params,previewToken:p.token}));
        uninstallReceipt(result);
      } catch(error) {
        showError('请核对卸载状态',error);
        requestReload();
      }
    };
  } catch(error) {
    if (popup.open && status.isConnected) {
      status.className='error';
      status.textContent='无法核对卸载范围。'+errorText(error);
    }
  } finally {if (backup) backup.disabled=false;}
}

function managedPackage(app) {
  return ['winget','scoop','yarn','pnpm','bun'].includes(app.kind);
}
function askUninstall(app) {
  if (!app?.canUninstall || !canActOn(app)) return;
  const trash=bundleOnly(app);
  const isMac=app.id.startsWith('macapp|');
  if (isMac && !trash) return askOneClick(app);
  const manager=trash ? (app.id.includes('unityeditor')
      ? '将该版本的编辑器、文档和配套模块移入废纸篓。Unity Hub、授权服务和其他版本保留。'
      : '仅将 GarageBand 应用移入废纸篓。保留工程、共享音色和用户数据。') :
    app.kind==='npm' ? '将从此安装目录移除全局包。' :
    managedPackage(app) ? '通过 '+sourceLabel(app)+' 移除所选安装。共用配置、会话和缓存保留。' :
    app.kind==='msix' ? 'Windows 将为当前用户移除此应用，应用数据也可能被删除。' :
    '将启动软件的卸载程序。它可能要求授权或移除应用数据。';
  const shared=app.backupProfile && ui.apps.some(other=>other.id!==app.id && other.backupProfile===app.backupProfile);
  const message=shared?'其他安装可能共用数据，建议先备份会话。':
    app.backupProfile?'如需保留会话，建议先备份。':'';
  showDialog('确认卸载',
    '<div class="brand">'+appIcon(app,32)+'<div><h3 class="select">'+display(fullName(app))+'</h3><span class="note">'+display(app.installType)+
    (app.version?'　版本 '+display(app.version):'')+'</span></div></div>'+
    (app.installLocation?'<div class="select detail-path">'+display(app.installLocation)+'</div>':'')+
    '<p>'+esc(manager)+'</p>'+(message?'<p>'+esc(message)+'</p>':'')+
    (trash||managedPackage(app)?'':'<details id="uninstall-scope"><summary>查看可能的残留</summary><div class="scope-list" role="status"></div></details>'),
    (app.backupProfile?'<button id="backup-first">'+icon('backup')+'先备份…</button>':'')+
    '<span class="spacer"></span><button id="uninstall-cancel" data-close>取消</button>'+
    '<button id="uninstall-confirm" class="danger">'+(trash?'移入废纸篓':'确认卸载')+'</button>',
    '#uninstall-cancel');
  const scope=$('#uninstall-scope');
  if (scope) scope.ontoggle=async()=>{
    if (!scope.open || scope.dataset.loaded) return;
    scope.dataset.loaded='1';
    const info=$('.scope-list',scope);
    const confirm=$('#uninstall-confirm');
    const backup=$('#backup-first');
    confirm.disabled=true;
    if (backup) backup.disabled=true;
    info.textContent='正在核对文件，未做任何更改…';
    try {
      const result=await invoke('scan_leftovers',{appId:app.id});
      const items=result.items;
      info.innerHTML=items.length
        ? '<p class="note">共 '+count(items.length)+' 项，卸载后重新核对。</p>'+
          items.map(i=>'<div class="scope-row"><span class="select">'+display(i.path)+'</span><span>'+
            (i.actionKind==='protected'?'已保护':bytes(i.size))+'</span></div>').join('')
        : '<p class="note">暂未发现可识别的残留。</p>';
    } catch(error) {
      info.textContent='无法预览。'+errorText(error);
      delete scope.dataset.loaded;
    } finally {
      confirm.disabled=false;
      if (backup) backup.disabled=false;
    }
  };
  bindAction('#backup-first',()=>{ popup.close(); showPreview(app,true); });
  $('#uninstall-confirm').onclick=async () => {
    popup.close();
    if (!canActOn(app)) return showError('未启动卸载','当前选择已变化，请重新选择软件。');
    try {
      await work('正在卸载 '+productName(app)+'…','正在核对安装来源。若出现卸载窗口，请按其中的提示操作。',()=>
        invoke('run_uninstall',{appId:app.id,actionToken:app.actionToken}));
      ui.refreshOnReturn=true;
      await showPreview(app,false,true);
    } catch(error) {
      showError('请核对卸载状态',error);
      requestReload();
    }
  };
}

function appActions(app) {
  if (!canActOn(app)) return;
  showDialog('软件操作','<div class="brand">'+appIcon(app,32)+'<div><h3>'+display(fullName(app))+'</h3><span class="note">'+
    display(app.installType)+'　'+display(app.version)+'</span></div></div>'+
    (app.installLocation?'<p class="select detail-path">'+display(app.installLocation)+'</p>':'')+
    (accessNote(app)?'<p class="note">'+display(accessNote(app))+'</p>':''),
    (app.backupProfile?'<button id="act-backup" class="primary">备份会话…</button>':'')+
    ($('#btn-scan').hidden?'':'<button id="act-scan">'+esc($('#btn-scan').textContent.trim())+'…</button>')+
    (app.canUninstall?'<button id="act-uninstall">卸载…</button>':'')+
    '<button id="act-cancel" data-close>取消</button>','#act-cancel');
  bindAction('#act-backup',()=>{popup.close();showPreview(app,true);});
  bindAction('#act-scan',()=>{popup.close();showPreview(app,false);});
  bindAction('#act-uninstall',()=>{popup.close();askUninstall(app);});
}
