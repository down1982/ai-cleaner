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
  if (ui.view!=='list'||ui.busy||!ui.config) return;
  const cfg=ui.config;
  let helper=null;
  try { helper=await invoke('helper_status'); } catch { helper=null; }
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
    '<h4>AI 体检与快捷操作</h4><p>点击“AI 体检”并行盘点全机缓存、会话与已卸载孤儿残留。'+(typeof IS_MAC!=='undefined'&&IS_MAC?'⌘F 搜索，↑ ↓ 选择，⌘R 刷新。':'Ctrl+F 搜索，↑ ↓ 选择，F5 刷新。')+'</p>'+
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

function askUninstall(app) {
  if (!app?.canUninstall || !canActOn(app)) return;
  const manager=app.kind==='npm' ? '将从下面的全局安装目录卸载此 npm 包。' :
    app.kind==='msix' ? 'Windows 将为当前用户移除此应用，应用自身的数据也可能被删除。' :
    app.installType.includes('macOS') ? '将停止相关后台进程与 launchd 服务并移除应用本体，随后可在残留页统一归档至 AI Cleaner 自有目录后清理。' :
    '将启动此软件的卸载程序，可能出现系统权限提示。';
  const shared = ui.apps.some(other=>other.id!==app.id && app.backupProfile && other.backupProfile===app.backupProfile);
  const message=app.backupProfile ? (shared?'检测到多个安装可能共用会话。请先备份，卸载后会重新检查共享情况。':'请先备份重要数据。卸载后的残留需要另行预览和确认。')
    :'卸载程序可能自行移除数据。AI Cleaner 对此安装来源的残留只提供预览。';
  showDialog('确认卸载',
    '<div class="brand">'+appIcon(app,32)+'<div><h3 class="select">'+display(fullName(app))+'</h3><span class="note">'+display(app.installType)+
    (app.version?'　版本 '+display(app.version):'')+'</span></div></div>'+
    (app.installLocation?'<div class="select detail-path">'+display(app.installLocation)+'</div>':'')+
    '<p>'+esc(manager)+'</p><p>'+esc(message)+'</p>',
    (app.backupProfile?'<button id="backup-first">'+icon('backup')+'先备份…</button>':'')+
    '<span class="spacer"></span><button id="uninstall-cancel" data-close>取消</button><button id="uninstall-confirm">确认卸载</button>',
    '#uninstall-cancel');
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
    (!app.canUninstall?'<p class="note">此安装来源不提供卸载操作。</p>':''),
    (app.backupProfile?'<button id="act-backup" class="primary">备份会话…</button>':'')+
    '<button id="act-scan">预览残留</button>'+(app.canUninstall?'<button id="act-uninstall">卸载…</button>':'')+
    '<button id="act-cancel" data-close>取消</button>','#act-cancel');
  bindAction('#act-backup',()=>{popup.close();showPreview(app,true);});
  bindAction('#act-scan',()=>{popup.close();showPreview(app,false);});
  bindAction('#act-uninstall',()=>{popup.close();askUninstall(app);});
}
