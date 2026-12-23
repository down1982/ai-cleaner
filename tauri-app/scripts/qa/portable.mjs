import {launch,write,root,pause} from './harness.mjs';
import {join,dirname,resolve,basename} from 'node:path';
import {readFile,readdir,mkdir,stat,rm,realpath,lstat,rmdir} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {execFileSync} from 'node:child_process';
import {createHash,randomBytes} from 'node:crypto';
import {fileURLToPath} from 'node:url';
import assert from 'node:assert/strict';

const fakePath='会话 目录';
const fixtures={
  '.codex/sessions/2026/12/12/测试.jsonl':'{"role":"user","text":"我需要一份副本"}\n',
  '.codex/archived_sessions/旧的会话.jsonl':'{"ok":true}\n',
  '.codex/history.jsonl':'{"history":true}\n',
  '.codex/config.toml':'# fixture\n',
  '.codex/auth.json':'never-copy-test-credential',
  '.codex/models_cache.json':'do-not-include-models',
  '.claude/projects/新建项目/test.jsonl':'{"demo":1}\n',
  '.claude/history.jsonl':'{"history":true}\n',
  '.claude/settings.json':'{}',
  '.claude/todos/skip.json':'not part of this backup'
};
const create=async dir=>{
  const home=join(dir,fakePath),appdata=join(home,'AppData','Roaming'),prefix=join(appdata,'npm');
  for(const [file,value] of Object.entries(fixtures)) await write(join(home,file),value);
  await mkdir(join(home,'Documents'),{recursive:true});
  await write(join(prefix,'node_modules','@anthropic-ai','claude-code','package.json'),JSON.stringify({name:'@anthropic-ai/claude-code',version:'2.1.33'}));
  await write(join(prefix,'node_modules','@openai','codex','package.json'),JSON.stringify({name:'@openai/codex',version:'0.172.0'}));
  await write(join(prefix,'node_modules','@google','gemini-cli','package.json'),JSON.stringify({name:'@google/gemini-cli',version:'0.9.0'}));
  await write(join(prefix,'node_modules','opencode-ai','package.json'),JSON.stringify({name:'opencode-ai',version:'1.9.0'}));
  return {USERPROFILE:home,LOCALAPPDATA:join(home,"AppData","Local"),WEBVIEW2_USER_DATA_FOLDER:join(home,"AppData","Local","wv"),APPDATA:appdata,HOME:home,NPM_CONFIG_PREFIX:prefix,NPM_CONFIG_USERCONFIG:null,NPM_CONFIG_GLOBALCONFIG:null,
    CODEX_HOME:null,CLAUDE_CONFIG_DIR:null,HTTPS_PROXY:'http://127.0.0.1:1',NO_PROXY:'127.0.0.1,localhost',ALL_PROXY:'http://127.0.0.1:1'};
};
// Release checks verify the ZIP allowlist before running this UI test. Never invoke an uninstall action.
const repo=resolve(dirname(fileURLToPath(import.meta.url)),'..','..');
const {version}=JSON.parse(await readFile(join(repo,'package.json'),'utf8'));
const zip=resolve(process.argv[2]||join(repo,'dist','AI-Cleaner-tauri-'+version+'-windows-x64.zip'));
assert.ok(zip.endsWith('.zip'));
const expected=(await readFile(zip+'.sha256','utf8')).slice(0,64);
assert.equal(createHash('sha256').update(await readFile(zip)).digest('hex'),expected);
const dest=join(root,'试用 便携版');
const ps=join(process.env.SystemRoot,'System32','WindowsPowerShell','v1.0','powershell.exe');
execFileSync(ps,['-NoProfile','-NonInteractive','-Command',
  "$ErrorActionPreference='Stop'\nAdd-Type -AssemblyName System.IO.Compression.FileSystem\n[IO.Compression.ZipFile]::ExtractToDirectory($env:AIC_QA_ZIP,$env:AIC_QA_PATH)"],
  {windowsHide:true,env:{...process.env,AIC_QA_ZIP:zip,AIC_QA_PATH:dest}});
assert.deepEqual((await readdir(dest)).sort(),['AI-Cleaner.exe','WebView2Loader.dll','使用说明.txt','ThirdPartyNotices.txt'].sort());
for(const file of await readdir(dest)){
  assert.deepEqual(await readFile(join(dest,file)),await readFile(join(zip.slice(0,-4),file)));
}
const app=await launch(join(dest,'AI-Cleaner.exe'),create);
const {js,click,until,key,screenshot,cdp,dir}=app;
const home=app.env.USERPROFILE,backups=join(home,'Documents','AI Cleaner Backups');
const data=(root,name)=>readFile(join(root,name),'utf8');
const select=async pkg=>{
  await until("!ui.loading&&ui.apps.length>0");
  await click('[data-tab=backup]');
  const idx=await js("ui.visible.findIndex(a=>a.kind==='npm'&&a.name==="+JSON.stringify(pkg)+")");
  assert.ok(idx>=0);
  await click('#sw-'+idx);
};
const preview=async ()=>{
  await click('#btn-backup');
  await until("ui.view==='preview'&&!ui.busy");
  assert.ok(await js("ui.preview.result.backupOnly && ui.preview.result.items.every(row=>!row.selectable)"));
  return await js("ui.preview.result.items.map(i=>[i.namePart,i.backup,i.fileCount])");
};
try {
  console.log('Startup',app.boot,await until("!ui.loading&&ui.apps.length>0"));
  assert.equal(await js("ui.version"),version);
  assert.equal(await js("document.title"),'AI Cleaner · 卸载 AI 工具');
  assert.equal(await js("ui.config.backupDir"),backups);
  assert.equal(home,join(dir,fakePath));
  await cdp('Emulation.setDeviceMetricsOverride',{width:960,height:600,mobile:false,deviceScaleFactor:1});
  assert.equal(await js("document.body.scrollWidth===innerWidth&&$('.toolbar').scrollWidth<=innerWidth"),true);
  // Ensure the WebView has keyboard focus after changing the simulated viewport.
  await click('#search');
  await until("document.activeElement.id==='search'");
  await key('F1',112);
  await until("!!$('#product-description')");
  assert.equal(await js("$('#product-description').textContent"),'卸载 AI 工具');
  assert.equal(await js("$('#client-status').textContent"),'');
  assert.ok(await js("$('#diag').value.includes(ui.version)&&!$('#diag').value.includes(ui.config.backupDir)"));
  await screenshot('fixture-about');
  await click('#check-client');
  await until("!ui.busy&&$('#client-status').textContent.includes('本地功能')");
  assert.ok(await js("!$('#update-save')&&!$('#client-status').textContent.includes('最新版本')"));
  await screenshot('fixture-client-offline');
  await click('#help-close');
  // Reproduce the UI snapshot of an interrupted MSIX policy check. No OS
  // permissions are changed. F5 must reload the real inventory from Rust.
  const completeBefore=await js("!ui.partial.includes('MSIX')");
  await js(`(()=>{
    const app={id:'msix|aic_qa_incomplete',kind:'msix',name:'AIC-QA-Incomplete-MSIX',
      publisher:'AI Cleaner QA',version:'1.0.0.0',installType:'MSIX',canUninstall:false,
      actionToken:'',sizeKb:0,installDate:'',installLocation:''};
    ui.icons.set(app.id,'');
    ui.partial=['MSIX'];
    publishInventory([app,...ui.apps]);
  })()`);
  await click('#search');
  await cdp('Input.insertText',{text:'AIC-QA-Incomplete-MSIX'});
  await until("ui.visible.length===1&&ui.visible[0].id==='msix|aic_qa_incomplete'");
  await click('#sw-0');
  assert.ok(await js("!$('#warning').hidden&&$('#warning').innerText.includes('已暂停清理，按 F5 重试')"));
  assert.ok(await js("$('#pane').innerText.includes('权限未核实')&&$('#btn-uninstall').disabled&&!$('#pane-uninstall')"));
  await key('F5',116);
  await until("!ui.loading&&!ui.apps.some(a=>a.id==='msix|aic_qa_incomplete')&&ui.apps.length>0");
  assert.ok(await js("!ui.error&&search.value==='AIC-QA-Incomplete-MSIX'&&ui.visible.length===0&&ui.selected===null"));
  if(completeBefore)assert.ok(await js("!ui.partial.includes('MSIX')&&!$('#warning').textContent.includes('商店应用')"));
  await click('#clear');
  console.log('PASS partial MSIX search and F5 retry');
  await select('@openai/codex');
  await click('#btn-uninstall');
  assert.equal(await js("document.activeElement.id"),"uninstall-cancel");
  await key('Enter',13);
  await until("!$('#dialog').open");
  await click('#search');
  await cdp('Input.insertText',{text:'不会匹配的关键字-92833'});
  assert.equal(await js("ui.visible.length===0&&ui.selected===null&&$('#btn-uninstall').disabled&&$('#btn-backup').disabled&&$('#btn-scan').disabled&&!$('#pane-uninstall')"),true);
  await key('Escape',27);
  await cdp('Input.insertText',{text:'Claude Code'});
  assert.equal(await js("ui.visible.some(a=>a.name==='@anthropic-ai/claude-code')"),true);
  await click('#clear');
  await cdp('Emulation.setDeviceMetricsOverride',{width:1120,height:720,mobile:false,deviceScaleFactor:1});
  assert.equal(await js("ui.config.backupDir"),backups);
  assert.equal(await js("ui.rules?.revision"),null);
  assert.ok(await js("ui.apps.some(a=>a.name==='opencode-ai'&&a.aiProfile==='opencode')&&ui.apps.some(a=>a.name==='@google/gemini-cli'&&a.aiProfile==='gemini-cli')"));
  await click('#btn-settings');
  await until("!!$('#settings-save') && $('#dialog').open");
  assert.ok(await js("!$('#dialog').innerText.includes('系统目录清理授权')"));
  await click('#check-rules');
  await until("!ui.busy && document.querySelector('#check-message').textContent.length>0");
  assert.match(await js("$('#check-message').textContent"),/本地规则/);
  await click('#auto-update');
  await click('#scan-hidden');
  await js("$('#backup-dir').value='relative-folder'");
  await click('#settings-save');
  await until("!ui.busy&&!$('#form-error').hidden");
  assert.match(await js("$('#form-error').textContent"),/完整文件夹路径/);
  await click('#settings-cancel');
  assert.ok(await js("ui.config.scanHidden && ui.config.autoUpdateRules"));
  await click('#btn-settings');
  await until("!!$('#settings-save') && $('#dialog').open");
  await click('#auto-update');
  await click('#settings-save');
  await until("!ui.busy&&!$('#dialog').open");
  const cfg=JSON.parse(await data(app.env.LOCALAPPDATA,'AICleaner/config.json'));
  assert.equal(cfg.autoUpdateRules,false);
  assert.equal(cfg.backupDir,backups);
  await click('#btn-history');
  await until("!!$('#history-table .empty')");
  await click('#history-close');
  await select('@openai/codex');
  await click('#btn-scan');
  await until("ui.view==='preview'&&!ui.busy");
  assert.ok(await js("$('#commit').hidden&&ui.preview.result.items.every(row=>!row.selectable&&!row.backup)"));
  assert.ok(await js("ui.preview.result.items.length>0 && !ui.preview.result.planId && !document.querySelector('#file-rows input:enabled')"));
  await screenshot('fixture-readonly');
  await click('#cancel-preview');
  await until("ui.view==='list'");
  const groups=await preview();
  console.log("Backup preview",groups);
  assert.deepEqual(groups.filter(row=>row[1]).map(row=>row[0]),['sessions','archived_sessions','history.jsonl','config.toml']);
  await screenshot('fixture-preview');
  await click('#commit');
  await until("ui.view==='done'&&!ui.busy",40000);
  await screenshot('fixture-done');
  assert.match(await js("$('#finish-detail').innerText"),/已备份 4 个文件/);
  for (const [file,value] of Object.entries(fixtures)) assert.equal(await data(home,file),value);
  const archive=(await readdir(backups)).find(f=>f.endsWith('.zip'));
  assert.ok(archive);
  await click('#done-history');
  await until("!!$('#backup-0')");
  assert.ok(await js("$('#history-choose')&&$('#record-detail').textContent.includes('归档会话 1')&&$('#record-detail').textContent.includes('配置 1')"));
  await click('#verify');
  await until("!ui.busy&&$('#verified').textContent.includes('校验通过')");
  await screenshot('fixture-history');
  await write(join(home,'.codex/config.toml'),'keep-live-config');
  for(let attempt=0;attempt<3;attempt++){
    await click('#recover');
    assert.equal(await js("$('#restore-path').textContent"),backups);
    assert.ok(await js("!!$('#restore-choose')"));
    await click('#restore-cancel');
    await until("!ui.busy&&!!$('#recover')");
  }
  assert.deepEqual(await readdir(backups),[archive]);
  await click('#recover');
  await until("!$('#restore-confirm').disabled");
  await cdp('Input.insertText',{text:'unmatched-qa-987654'});
  assert.ok(await js("$('#restore-confirm').disabled"));
  await until("$('#restore-match-stat').textContent.includes('匹配 0')");
  await js("$('#restore-filter').value='';$('#restore-filter').dispatchEvent(new Event('input'))");
  await until("!$('#restore-confirm').disabled");
  await screenshot('fixture-restore-confirm');
  await click('#restore-confirm');
  await until("!ui.busy&&!!$('#open-restored')");
  await screenshot('fixture-restored');
  const restored=await js("$('#dialog dd').textContent");
  assert.equal(dirname(restored),backups);
  assert.equal(await data(restored,'config.toml'),fixtures['.codex/config.toml']);
  assert.equal(await data(restored,'sessions/2026/12/12/测试.jsonl'),fixtures['.codex/sessions/2026/12/12/测试.jsonl']);
  assert.equal(await data(home,'.codex/config.toml'),'keep-live-config');
  assert.deepEqual((await readdir(restored)).sort(),['archived_sessions','config.toml','history.jsonl','sessions']);
  await key('Escape',27);
  await click('#done');
  await until("ui.view==='list'");
  await select('@anthropic-ai/claude-code');
  await preview();
  await write(join(home,'.claude/settings.json'),'{"updated":true}');
  await click('#commit');
  await until("ui.view==='done'&&!ui.busy");
  await screenshot('fixture-failure');
  assert.match(await js("$('#finish-detail').innerText"),/原文件已保留/);
  assert.equal((await readdir(backups)).filter(n=>n.endsWith('.zip')).length,1);
  await click('#again');
  await until("ui.view==='preview'&&!ui.busy");
  await click('#commit');
  await until("ui.view==='done'&&!ui.busy");
  assert.match(await js("$('#finish-detail').innerText"),/已备份 3 个文件/);
  assert.equal(await data(home,'.claude/settings.json'),'{"updated":true}');
  assert.equal((await readdir(backups)).filter(n=>n.endsWith('.zip')).length,2);
  await click('#done-history');
  await until("!!$('#backup-1')");
  const zip2=(await readdir(backups)).find(x=>x.endsWith('.zip')&&x!==archive);
  assert.ok(zip2&&(await js("$('#record-detail').textContent")).includes(zip2));
  await click('#verify');
  await until("!ui.busy&&$('#verified').textContent.includes('校验通过')");
  const liveSettings='{"newer":true}';
  await write(join(home,'.claude/settings.json'),liveSettings);
  await click('#recover');
  // Filtering must not submit a restore. Only an explicit confirmation
  // writes a copy, and in-place restore must not be selected by default.
  await until("document.activeElement.id==='restore-filter' && !$('#restore-confirm').disabled");
  assert.equal(await js("document.querySelector('input[name=restore-mode]:checked').value"),'copy');
  const beforeEnter=(await readdir(backups)).sort();
  await key('Enter',13);
  await pause(180);
  assert.ok(await js("!ui.busy && $('#dialog').open && document.activeElement.id==='restore-filter'"));
  assert.deepEqual((await readdir(backups)).sort(),beforeEnter);
  assert.equal(await data(home,'.claude/settings.json'),liveSettings);
  await click('#restore-confirm');
  await until("!ui.busy&&!!$('#open-restored')");
  const claudeCopy=await js("$('#dialog dd').textContent");
  assert.equal(dirname(claudeCopy),backups);
  assert.notEqual(claudeCopy,restored);
  assert.deepEqual((await readdir(claudeCopy)).sort(),['history.jsonl','projects','settings.json']);
  for(const file of ['projects/新建项目/test.jsonl','history.jsonl'])
    assert.equal(await data(claudeCopy,file),fixtures['.claude/'+file]);
  assert.equal(await data(claudeCopy,'settings.json'),'{"updated":true}');
  assert.equal(await data(home,'.claude/settings.json'),liveSettings);
  assert.equal(await data(home,'.claude/todos/skip.json'),fixtures['.claude/todos/skip.json']);
  console.log('PASS Claude Code restore: 3 files, live settings preserved');
  await screenshot('fixture-claude-restored');
  await click('#restore-back');
  await until("!ui.busy&&!!$('#backup-1')");
  assert.ok((await js("$('#record-detail').textContent")).includes(zip2));
  await write(join(backups,zip2),'bad zip');
  await click('#verify');
  await until("!ui.busy&&!$('#form-error').hidden");
  await screenshot('fixture-invalid');
  await click('#history-refresh');
  await until("!ui.busy&&$('#verify').disabled");
  assert.ok(await js("$('#recover').disabled"));
  await click('#history-close');
  await click('#done');
  await until("ui.view==='list'");
  await select('@openai/codex');
  // A single 128 MiB file bypasses compression and may finish before
  // the progress dialog is shown. Keep the same total below the per-file
  // store threshold so the cancel button can be exercised on fast disks.
  const large=Array.from({length:8},(_,i)=>join(home,'.codex/sessions/large-'+i+'.jsonl'));
  const chunk=randomBytes(16*1024*1024);
  for (const file of large) await write(file,chunk);
  await preview();
  await click('#commit');
  await until("$('#busy').open&&!$('#stop-transfer').hidden&&ui.transfer?.phase==='backup'");
  await click('#stop-transfer');
  await until("ui.view==='done'&&!ui.busy");
  assert.match(await js("$('#finish-detail').innerText"),/操作已取消，原文件已保留/);
  for (const file of large) {
    assert.equal((await stat(file)).size,chunk.length);
    assert.ok((await readFile(file)).equals(chunk));
  }
  assert.equal((await readdir(backups)).filter(name=>name.endsWith('.partial')).length,0);
  assert.equal((await readdir(backups)).filter(name=>name.endsWith('.zip')).length,2);
  assert.deepEqual(app.errors,[]);
  console.log('PASS Windows portable smoke test');
} catch(e) {
  console.error("Errors",app.errors.slice(0,3));
  await screenshot('fixture-fail');
  throw e;
} finally { await app.stop(); }

// This is reached only after the test has passed. Preserve failures for local investigation.
if(process.env.AICLEANER_QA_SCREENSHOTS!=='1'){
  const actual=await realpath(root);
  const temp=await realpath(tmpdir());
  assert.equal(dirname(actual).toLowerCase(),temp.toLowerCase());
  assert.match(basename(actual),/^aic-qa-[a-zA-Z0-9]{6}$/);
  assert.equal(actual.toLowerCase(),resolve(temp,basename(root)).toLowerCase());
  assert.ok(!(await lstat(root)).isSymbolicLink());
  // An IME may create and keep files open in LocalLow. Leave that unrelated directory alone.
  for(const owned of [dest,join(home,'.codex'),join(home,'.claude'),backups,
      join(app.env.APPDATA,'npm'),join(app.env.LOCALAPPDATA,'AICleaner'),app.env.WEBVIEW2_USER_DATA_FOLDER]) {
    const resolved=await realpath(owned).catch(()=>null);
    if(!resolved)continue;
    assert.ok(resolved.startsWith(actual+'\\') && resolved.toLowerCase()===resolve(owned).toLowerCase());
    assert.ok(!(await lstat(owned)).isSymbolicLink());
    try { await rm(resolved,{recursive:true,maxRetries:0}); }
    catch {
      await pause(600);
      if(await realpath(owned).catch(()=>null)===resolved) {
        await rm(resolved,{recursive:true,maxRetries:0}).catch(()=>console.warn('QA file still in use:',owned));
      }
    }
  }
  for(const folder of [dirname(backups),app.env.APPDATA,app.env.LOCALAPPDATA,join(home,'AppData'),home,dir,actual]){
    if(folder===actual||resolve(folder).startsWith(actual+'\\'))await rmdir(folder).catch(()=>{});
  }
} else console.log('Screenshots and QA data retained in',root);
