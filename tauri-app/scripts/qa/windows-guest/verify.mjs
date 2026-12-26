// This file is copied to a read-only VM disc. It must never run on a workstation.
import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {createHash} from 'node:crypto';
import {hostname,userInfo} from 'node:os';
import {basename,dirname,join,resolve,relative,parse} from 'node:path';
import {promisify} from 'node:util';
import {readFile,writeFile,readdir,lstat,mkdir,access} from 'node:fs/promises';
import {fileURLToPath} from 'node:url';

const machine=hostname().toLowerCase();
assert.equal(process.platform,'win32');
assert.match(machine,/^aic-qa-[a-f0-9]{8}$/);
assert.equal(userInfo().username,'验收用户');
const disc=dirname(fileURLToPath(import.meta.url));
assert.equal(disc,parse(disc).root);
assert.notEqual(disc.toUpperCase(),'C:\\');
const load=async file=>JSON.parse(await readFile(file,'utf8'));
const id=await load('C:\\Windows\\AIC-Lab\\identity.json');
assert.deepEqual(await load(join(disc,'identity.json')),id);
const job=await load(join(disc,'job.json'));
const run=id.run;
assert.match(run,/^[a-f0-9]{12}$/);
assert.equal(id.name.toLowerCase(),machine);
assert.equal(job.run,run);
assert.ok(['full','msi','machine','storage','extended','msix-lock','keyboard'].includes(job.mode));
const base=join('C:\\Users','验收用户','AppData','Local','AIC-Lab-'+run);
assert.equal(process.cwd(),base);
assert.equal(process.execPath.toLowerCase(),join(base,'node-v24.14.0-win-x64','node.exe').toLowerCase());
const exe=join(base,'中文 便携版','AI-Cleaner.exe');
const report=join(base,'report');
const execute=promisify(execFile);
const sha=bytes=>createHash('sha256').update(bytes).digest('hex');
const ps='C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe';
const exists=async path=>{try{await access(path);return true}catch(e){if(e.code==='ENOENT')return false;throw e}};
const records=[];
let active, failed=0;
function record(name,detail={}) {
  const entry={name,detail,utc:new Date().toISOString()};
  records.push(entry);
  console.log('QA:'+Buffer.from(JSON.stringify(entry)).toString('base64'));
}
async function guest(action,...params) {
  assert.equal(hostname().toLowerCase(),machine);
  const args=['-NoProfile','-NonInteractive','-ExecutionPolicy','RemoteSigned','-File',join(disc,'fixture.ps1'),'-Action',action,...params];
  let response;
  try {
    response=await execute(ps,args,{cwd:base,windowsHide:true,timeout:120000,encoding:'utf8'});
  } catch(e) {
    throw Error('Guest '+action+' failed: '+(e.stderr||e.message).slice(0,1400));
  }
  return JSON.parse(response.stdout.trim().split(/\r?\n/).at(-1));
}
async function gate(){
  const proof=await guest('assert');
  assert.ok(proof.run===run&&proof.offline&&!proof.administrator&&proof.version===job.version);
}
await gate();
assert.equal(sha(await readFile(exe)),job.exe.toLowerCase());
const {launch,write,pause}=await import('./harness.mjs');
const ordinaryLabels=['EXE '+run+' primary','EXE '+run+' delayed','EXE '+run+' old','MSI '+run,'MSIX '+run].map(x=>'AIC QA '+x);
const appFor=async (setup=async()=>{})=>{
  await gate();
  active=await launch(exe,async dir=>{
    const home=join(dir,'测试用户'), local=join(home,'AppData','Local'), roaming=join(home,'AppData','Roaming');
    for(const item of [local,roaming,join(home,'Documents')])await mkdir(item,{recursive:true});
    for(const name of ordinaryLabels) await write(join(roaming,name,'retain.txt'),run);
    const prefix=join(roaming,'npm');
    const vars={USERPROFILE:home,HOME:home,APPDATA:roaming,LOCALAPPDATA:local,
      WEBVIEW2_USER_DATA_FOLDER:join(local,'wv'),NPM_CONFIG_PREFIX:prefix,
      PATH:[dirname(process.execPath),prefix,join(local,'npm'),process.env.PATH].join(';'),
      CODEX_HOME:null,CLAUDE_CONFIG_DIR:null,NPM_CONFIG_GLOBALCONFIG:null,NPM_CONFIG_USERCONFIG:null,
      NODE_OPTIONS:null,NODE_PATH:null};
    await setup(vars);
    return vars;
  },{timeout:65000});
  const a=active;
  await ready(a);
  assert.equal(await a.js('ui.version'),job.version);
  const partial=await a.js('ui.partial');
  const store=await a.js("({count:ui.apps.filter(p=>p.kind==='msix').length,removable:ui.apps.filter(p=>p.kind==='msix'&&p.canUninstall).length})");
  record('inventory-policy',{partial,...store});
  assert.deepEqual(partial,[]);
  assert.equal(await a.js('ui.error'),'');
  assert.equal(await a.js('ui.config.backupDir'),join(a.env.USERPROFILE,'Documents','AI Cleaner Backups'));
  assert.equal(await a.js("ui.rules?.revision??null"),null);
  record('ui-ready',{startup:a.boot,inventory:a.elapsed(),version:job.version,scale:await a.js('devicePixelRatio'),window:await a.js('[innerWidth,innerHeight]')});
  return a;
};
async function shot(a,label){
  assert.match(label,/^[a-z0-9-]{1,52}$/);
  await pause(250);
  const shot=await a.cdp('Page.captureScreenshot',{format:'jpeg',quality:80,fromSurface:true});
  await writeFile(join(report,label+'.jpg'),Buffer.from(shot.data,'base64'));
  if(job.version==='0.5.0'&&job.scale===100&&['full','extended','keyboard'].includes(job.mode)&&
      ['keyboard-found','software','about','backup-preview','backup-verified','invalid-zip','locked-file','cleanup-confirm','cleanup-done',
       'cleanup-restored','external-backups','restore-elsewhere','restore-elsewhere-done','full-during-backup'].includes(label)){
    await a.cdp('Page.bringToFront');
    const frame=await guest('frame','-AppProcess',String(a.instance.pid),'-Target',label);
    record('window-frame',frame);
  }
}
async function visibleControls(a,selectors,label) {
  const geometry=await a.js(`(()=>{
    const controls=${JSON.stringify(selectors)}.map(selector=>{
      const el=document.querySelector(selector);
      if(!el)return {selector,shown:false};
      const r=el.getBoundingClientRect();
      const mid=document.elementFromPoint(r.x+r.width/2,r.y+r.height/2);
      const shown=r.width>0&&r.height>0&&r.left>=-0.5&&r.top>=-0.5&&r.right<=innerWidth+0.5&&r.bottom<=innerHeight+0.5&&el.contains(mid);
      return {selector,shown};
    });
    return {width:innerWidth,height:innerHeight,scale:devicePixelRatio,clipped:controls.filter(x=>!x.shown).map(x=>x.selector)};
  })()`);
  record('visible-controls',{label,...geometry});
  assert.deepEqual(geometry.clipped,[]);
}
async function ready(a){
  await a.until("ui.view==='list'&&!ui.busy&&!ui.loading&&!ui.rulesChanged&&!$('#dialog').open&&ui.apps.length>0",80000);
}
const selected=a=>a.js("selectedApp()");
async function pick(a,spec) {
  await ready(a);
  assert.equal(await a.js("ui.filter"),'all');
  const predicate=entry=>entry.kind===spec.kind&&entry.name===spec.name&&(!spec.location||entry.installLocation.toLowerCase()===spec.location.toLowerCase());
  const all=await a.js('ui.visible');
  const matches=all.filter(predicate);
  if(matches.length!==1)record('inventory-mismatch',{sample:spec.name,rows:all.filter(x=>x.name===spec.name).map(x=>({id:x.id,kind:x.kind,version:x.version}))});
  assert.equal(matches.length,1,'Expected a unique sample: '+spec.name);
  const target=matches[0];
  if(spec.key===job.product){
    record('msi-identity',{id:target.id,version:target.version,source:target.installType});
    if(job.version!=='0.4.0')assert.match(target.installType,job.mode==='machine'?/所有用户.*MSI/:/当前用户.*MSI/);
  }
  assert.equal(target.publisher,spec.publisher);
  assert.equal(target.version,spec.version);
  if(spec.kind==='msix')record('msix-permission',{version:target.version,allowed:target.canUninstall,
    bound:target.actionToken.length===64,expectedFamily:target.id==='msix|'+spec.family.toLowerCase()});
  assert.ok(target.canUninstall&&target.actionToken.length===64);
  if(spec.kind==='app') assert.equal(target.id, 'SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\'+spec.key+'\\'+(spec.hive||'当前用户'));
  else if(spec.kind==='msix') assert.equal(target.id,'msix|'+spec.family.toLowerCase());
  else {
    assert.equal(spec.kind,'npm');
    assert.equal(target.name,'@openai/codex');
    assert.ok(target.id.startsWith('npm|')&&target.id.endsWith('|@openai/codex'));
    assert.ok(target.installLocation.startsWith(a.dir+'\\'));
  }
  await a.click('#sw-'+all.indexOf(target));
  assert.equal((await selected(a)).actionToken,target.actionToken);
  return target;
}
async function openConfirm(a,spec){
  const entry=await pick(a,spec);
  await a.click('#btn-uninstall');
  await a.until("$('#dialog').open && !!$('#uninstall-confirm')");
  assert.equal(await a.js('document.activeElement.id'),'uninstall-cancel');
  const text=await a.js("$('#dialog').innerText");
  assert.ok(text.includes(spec.name)&&text.includes(spec.version),'Confirmation did not identify the exact sample: '+text);
  assert.equal((await selected(a)).id,entry.id);
  return entry;
}
async function cancel(a,spec) {
  await openConfirm(a,spec);
  await a.key('Enter',13);
  await ready(a);
  await spec.pre();
  record('confirmation-cancelled',{sample:spec.name,kind:spec.kind,retained:true});
}
async function confirm(a,spec,{expectError,mutate,msiAnswer,allowCancel=false}={}) {
  const entry=await openConfirm(a,spec);
  await spec.pre();
  if(mutate)await mutate();
  await gate();
  assert.deepEqual((await selected(a)).actionToken,entry.actionToken);
  assert.ok(await a.js("$('#dialog').open&&!!$('#uninstall-confirm')&&!ui.busy"));
  let helper;
  if(msiAnswer) {
    assert.equal(spec.key,job.product);
    helper=guest('msi-dialog','-AppProcess',String(a.instance.pid),'-Answer',msiAnswer)
      .then(value=>({value}),error=>({error}));
  }
  const start=Date.now();
  await a.click('#uninstall-confirm');
  if(helper){
    const dialog=await helper;
    if(dialog.error)throw dialog.error;
    record('msi-os-dialog',dialog.value);
  }
  await a.until("!ui.busy&&(ui.view==='preview'||($('#dialog').open&&!!$('#close-error')))",150000);
  const elapsed=Date.now()-start;
  if(await a.js("$('#dialog').open")) {
    const message=await a.js("$('#dialog').innerText");
    record('uninstall-feedback',{sample:spec.name,message,ms:elapsed});
    await a.click('#close-error');
    await ready(a);
    if(allowCancel&&/取消|1603|权限/.test(message))return false;
    if(!expectError) throw Error(message);
    assert.match(message,expectError);
    return false;
  }
  assert.equal(await a.js("ui.preview.app.id"),entry.id);
  assert.equal(await a.js("ui.preview.afterUninstall"),true);
  assert.equal(await a.js("$('#preview-title').innerText.includes('卸载后预览')"),true);
  assert.ok(!expectError,'Unexpected successful uninstall: '+spec.name);
  record('uninstall-acknowledged',{sample:spec.name,version:spec.version,ms:elapsed});
  return true;
}
async function checkReadOnly(a,spec,label) {
  const result=await a.js('ui.preview.result');
  assert.equal(result.planId,0);
  assert.equal(await a.js("$('#commit').hidden"),true);
  assert.ok(result.items.some(i=>i.path===join(a.env.APPDATA,spec.name)),'Expected a real, read-only residual');
  assert.ok(result.items.every(i=>!i.selectable&&!i.backup));
  assert.ok(await a.js("[...document.querySelectorAll('#file-rows input')].every(n=>n.disabled)"));
  await shot(a,label+'-preview');
  await a.click('#cancel-preview');
  await ready(a);
  assert.equal(await readFile(join(a.env.APPDATA,spec.name,'retain.txt'),'utf8'),run);
  assert.equal((await a.js("ui.apps")).some(x=>x.name===spec.name),false);
  record('readonly',{sample:spec.name,count:result.items.length,preserved:true});
}
async function runCase(name,test){
  if(['machine','msi'].includes(job.mode)&&!['msi','non-targets'].includes(name))return;
  if(job.mode==='keyboard'&&!['keyboard','non-targets'].includes(name))return;
  if(job.mode==='msix-lock'&&!['msix','non-targets'].includes(name))return;
  if(job.mode==='extended'&&!name.startsWith('extra-')&&name!=='non-targets')return;
  if(job.mode==='storage'&&!name.startsWith('storage-')&&name!=='non-targets')return;
  record('case',{name});
  try {
    await test();
    if(active)assert.deepEqual(active.errors,[]);
    record('pass',{name});
  } catch(error) {
    failed++;
    if(active)await shot(active,name+'-failure').catch(()=>{});
    record('failure',{name,detail:String(error.stack||error).slice(0,2100)});
  } finally {
    if(active){await active.stop();active=null}
    await writeFile(join(report,'events.json'),JSON.stringify(records,null,2));
  }
}

function exeSpec(tag){
  return {
    kind:'app',name:'AIC QA EXE '+run+' '+tag,key:'AICLab-'+run+'-'+tag,publisher:'AI Cleaner QA',
    version:'1.0.0',location:join(base,'测试 程序 '+tag),
    pre:async()=>{
      const state=await guest('query-exe','-Tag',tag);
      assert.ok(state.matches&&state.registered&&state.marker&&state.file,'EXE installation changed');
    }
  };
}
async function exeGone(tag) {
  const status=await guest('query-exe','-Tag',tag);
  assert.ok(!status.registered&&!status.file&&!status.marker&&status.receipt.endsWith('removed '+run+'\n'));
  record('exe-independent',{tag,...status});
}
const exeMode=(tag,mode)=>writeFile(join(base,tag+'.mode'),mode);
const catalogBefore=(await guest('catalog')).map(item=>item.digest);
assert.ok(catalogBefore.length>0&&catalogBefore.every(key=>typeof key==='string'&&key.length===44));
await runCase('msi',async()=>{
  const state=await guest('install-msi');
  record('msi-installed',state);
  assert.ok(state.matches&&state.keys.length===1&&state.keys[0].PSChildName===job.product);
  const currentUser='HKCU:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall';
  const machine64='HKLM:\\SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall';
  const root=state.keys[0].root;
  assert.ok(root===currentUser||root===machine64);
  const spec={
    kind:'app',name:'AIC QA MSI '+run,key:job.product,publisher:'AI Cleaner QA',version:'1.0.0',
    hive:root===currentUser?'当前用户':'系统 · 64 位',
    pre:async()=>{
      const s=await guest('query-msi');
      assert.ok(s.keys.length===1&&s.keys[0].PSChildName===job.product&&s.keys[0].root===root);
      assert.ok(s.matches&&s.registered&&s.file&&s.marker&&s.productState===5&&s.guid===job.product,JSON.stringify(s));
    }
  };
  await spec.pre();
  const a=await appFor();
  await cancel(a,spec);
  if(job.mode==='machine'){
    assert.equal(root,machine64);
    assert.equal(String(state.details.AssignmentType),'1');
    record('machine-msi-scope',{allUsers:true,standardUser:true,hklm:true});
  }
  await confirm(a,spec,{msiAnswer:'no',expectError:/取消/});
  await spec.pre();
  if(job.mode==='machine') {
    record('machine-msi-cancel-retained',{registered:true,file:true,marker:true});
    // The operator can cancel the first Windows consent prompt. Windows may
    // also allow a managed uninstall without presenting a credential dialog.
    const finished=await confirm(a,spec,{msiAnswer:'yes',allowCancel:true});
    if(!finished) {
      await spec.pre();
      record('machine-consent-declined',{registered:true,file:true,marker:true});
      await confirm(a,spec,{msiAnswer:'yes'});
    }
  } else {
    await guest('arm-msi');
    await confirm(a,spec,{msiAnswer:'fail',expectError:/1603/});
    await spec.pre();
    await guest('disarm-msi');
    await confirm(a,spec,{msiAnswer:'yes'});
  }
  const gone=await guest('query-msi');
  record('msi-independent',gone);
  assert.ok(!gone.registered&&!gone.arp&&!gone.file&&!gone.marker&&gone.productState===-1);
  await checkReadOnly(a,spec,'msi');
});
await runCase('exe',async()=>{
  record('sample-compiled',await guest('build-exe'));
  const spec=exeSpec('primary');
  record('exe-installed',await guest('install-exe','-Tag','primary'));
  const a=await appFor();
  await cancel(a,spec);
  assert.equal((await guest('query-exe')).receipt,'');
  if(job.version!=='0.4.0') {
    await confirm(a,spec,{mutate:()=>guest('protect-exe'),expectError:/已变化|仅供查看/});
    const restricted=(await a.js('ui.apps')).filter(x=>x.name===spec.name);
    assert.ok(restricted.length===1&&!restricted[0].canUninstall);
    const proof=await guest('unprotect-exe');
    assert.ok(proof.registered&&proof.file&&proof.marker&&!proof.receipt);
    record('no-remove-respected',{retained:true,invoked:false});
    await a.js('reload()');
    await ready(a);
  }
  for(const [mode,error] of [['cancel',/取消/],['failure',/1603/],['nochange',/尚未确认|未确认|仍在安装/]]){
    await exeMode('primary',mode);
    await confirm(a,spec,{expectError:error});
    await spec.pre();
    assert.ok((await guest('query-exe')).receipt.includes('/remove '+mode+'\n'));
  }
  await exeMode('primary','success');
  await confirm(a,spec);
  await exeGone('primary');
  await checkReadOnly(a,spec,'exe');
});
await runCase('exe-upgrade',async()=>{
  const spec=exeSpec('old');
  await guest('install-exe','-Tag','old');
  const a=await appFor();
  await exeMode('old','success');
  await confirm(a,spec,{mutate:()=>guest('mutate-exe','-Tag','old'),expectError:/已变化|重新确认|已更改/});
  assert.equal((await guest('query-exe','-Tag','old')).receipt,'');
  await spec.pre();
  spec.version='2.0.0';
  await confirm(a,spec);
  await exeGone('old');
  await checkReadOnly(a,spec,'upgrade');
});
await runCase('exe-delayed',async()=>{
  const spec=exeSpec('delayed');
  await guest('install-exe','-Tag','delayed');
  const a=await appFor();
  await exeMode('delayed','late');
  let error;
  try { await confirm(a,spec); }catch(e){error=e}
  if(error)await pause(6600);
  await exeGone('delayed');
  if(error)throw error;
  await checkReadOnly(a,spec,'delayed');
});
await runCase('msix',async()=>{
  let state=await guest('install-msix');
  for(let tries=0;!state.launcher&&tries<8;tries++){ await pause(1300);state=await guest('query-msix') }
  record('msix-installed',state);
  assert.ok(state.matches&&state.registered);
  const spec={
    kind:'msix',name:'AIC QA MSIX '+run,publisher:'CN=AICLab-'+run,family:state.family,version:'1.0.0.0',
    pre:async()=>{
      const s=await guest('query-msix');
      assert.ok(s.matches&&s.registered&&s.family===state.family&&s.version===spec.version);
    }
  };
  const a=await appFor();
  await cancel(a,spec);
  if(job.mode==='msix-lock'){
    const entry=await openConfirm(a,spec);
    await spec.pre();
    let done;
    const handle=guest('hold-msix').then(value=>done={value},error=>done={error});
    const held=join(base,'msix-held');
    for(let i=0;i<300&&!done&&!(await exists(held));i++)await pause(100);
    if(done?.error)throw done.error;
    assert.equal(await readFile(held,'utf8'),state.fullName);
    let reportedRemoved=false;
    try {
      await gate();
      assert.equal((await selected(a)).actionToken,entry.actionToken);
      assert.ok(await a.js("$('#dialog').open&&!!$('#uninstall-confirm')&&!ui.busy"));
      await a.click('#uninstall-confirm');
      await a.until("!ui.busy&&(ui.view==='preview'||($('#dialog').open&&!!$('#close-error')))",85000);
      await shot(a,'msix-in-use');
      reportedRemoved=await a.js("ui.view==='preview'&&!$('#dialog').open");
      const message=reportedRemoved?'':await a.js("$('#dialog').innerText");
      const actual=await guest('query-msix');
      const retained=(await readFile(join(a.env.APPDATA,spec.name,'retain.txt'),'utf8'))===run;
      record('msix-in-use',{reportedRemoved,registered:actual.registered,message,retained});
      assert.ok(retained);
      if(reportedRemoved){
        assert.equal(await a.js("ui.preview.app.id"),entry.id);
        assert.equal(actual.registered,false);
      }else{
        assert.ok(actual.registered&&actual.matches&&actual.fullName===state.fullName);
        assert.match(message,/Windows 未能确认 MSIX 卸载完成|Windows 仍登记着这个应用/);
        assert.equal(await a.js("ui.view"),'list');
        await a.click('#close-error');
      }
    }finally{
      await guest('free-msix');
      const held=await handle;
      if(held.error)throw held.error;
      const {events,...holder}=held.value;
      assert.deepEqual(holder,{held:true,released:true,package:state.fullName,exclusive:job.exclusiveManifest===true});
      assert.ok(Array.isArray(events)&&events.every(e=>Number.isInteger(e.id)&&e.codes.every(c=>/^0x[0-9a-f]{8}$/i.test(c))));
      record('msix-lock-released',held.value);
    }
    if(!reportedRemoved){
      await ready(a);
      await spec.pre();
      await confirm(a,spec);
    }
    const gone=await guest('query-msix');
    record('msix-independent',gone);
    assert.ok(!gone.registered);
    await checkReadOnly(a,spec,'msix-after-lock');
    return;
  }
  await confirm(a,spec,{
    mutate:async()=>{
      const next=await guest('upgrade-msix');
      assert.ok(next.matches&&next.family===state.family&&next.version==='1.0.1.0');
      record('msix-upgraded',next);
    }, expectError:/已变化|重新确认|已更改/
  });
  spec.version='1.0.1.0';
  await spec.pre();
  await confirm(a,spec);
  const gone=await guest('query-msix');
  record('msix-independent',gone);
  assert.ok(!gone.registered);
  await checkReadOnly(a,spec,'msix');
});

const appPackage='@openai/codex';
const npmCli=join(dirname(process.execPath),'node_modules','npm','bin','npm-cli.js');
const other='aic-neighbour-'+run;
const parentVersion='0.0.1-qa.x'+run;
const nextVersion='0.0.2-qa.x'+run;
const contents={
  'sessions/2026/12/12/会话.jsonl':'{"role":"user","text":"clean guest '+run+'"}\n',
  'archived_sessions/去年.jsonl':'{"archived":"'+run+'"}\n',
  'history.jsonl':'{"sample":"'+run+'"}\n',
  'config.toml':'# offline QA '+run+'\n'
};
const exclusions={
  'auth.json':'fixture-credential-'+run,
  'models_cache.json':'fixture-cache-'+run,
  'unrelated.txt':'keep-'+run
};
const allFiles={...contents,...exclusions};
const npmFolder=p=>join(p,'node_modules','@openai','codex');
async function npm(args,where=base) {
  assert.ok(where===base||where.startsWith(base+'\\'));
  const result=await execute(process.execPath,[npmCli,...args,'--offline','--ignore-scripts','--no-audit','--no-fund','--no-update-notifier'],{cwd:where,windowsHide:true,timeout:60000});
  return result.stdout.trim();
}
async function installNpm(vars,version,prefix,name=appPackage) {
  await gate();
  assert.ok([join(vars.APPDATA,'npm'),join(vars.LOCALAPPDATA,'npm')].includes(prefix));
  assert.ok([appPackage,other].includes(name));
  const source=join(base,'pkgs',(name===other?'other':'codex')+'-'+version);
  const manifest={name,version,author:'AI Cleaner QA',description:'Offline sample only',private:true};
  if(name===appPackage)manifest.bin={codex:'index.js'};
  await write(join(source,'package.json'),JSON.stringify(manifest));
  await write(join(source,'index.js'),'#!/usr/bin/env node\n// deliberately inert QA sample '+run+'\n');
  const tarball=JSON.parse(await npm(['pack','--json'],source))[0].filename;
  assert.equal(basename(tarball),tarball);
  await npm(['install','-g','--prefix',prefix,join(source,tarball)]);
  const row=await load(join(prefix,'node_modules',name,'package.json'));
  assert.ok(row.version===version&&row.author==='AI Cleaner QA'&&row.name===name);
  if(name===appPackage)assert.ok(await exists(join(prefix,'codex.cmd')));
  record('npm-installed',{name,version,prefix:prefix===join(vars.APPDATA,'npm')?'roaming':'local',tarball:sha(await readFile(join(source,tarball)))});
}
async function npmState(prefix){
  const out=JSON.parse(await npm(['list','-g','--depth=0','--json','--prefix',prefix]));
  return {version:out.dependencies?.[appPackage]?.version??null,neighbour:out.dependencies?.[other]?.version??null,
    folder:await exists(npmFolder(prefix)),shims:await Promise.all(['codex','codex.cmd','codex.ps1'].map(name=>exists(join(prefix,name))))};
}
function npmSpec(prefix,version){
  return {
    kind:'npm',name:appPackage,version,publisher:'AI Cleaner QA',location:npmFolder(prefix),
    pre:async()=>{
      const state=await npmState(prefix);
      assert.equal(state.version,version);
      assert.ok(state.shims.every(Boolean)&&state.folder);
      assert.equal((await load(join(npmFolder(prefix),'package.json'))).author,'AI Cleaner QA');
      assert.ok(!(await lstat(npmFolder(prefix))).isSymbolicLink());
    }
  };
}
async function verifySamples(root,entries) {
  for(const [name,value] of Object.entries(entries)){
    const path=join(root,name);
    if(value===null)assert.equal(await exists(path),false,'Path should have been removed: '+name);
    else assert.equal(await readFile(path,'utf8'),value);
  }
}
async function verifyZip(path,expected){
  const entries=await guest('inspect-zip','-Target',path);
  assert.deepEqual(entries.map(x=>x.entry).sort(),['manifest.json',...Object.keys(expected).map(k=>'data/'+k)].sort());
  for(const [name,value] of Object.entries(expected)){
    const item=entries.find(e=>e.entry==='data/'+name);
    assert.equal(item.hash,sha(value));
    assert.equal(item.bytes,Buffer.byteLength(value));
  }
  record('zip-external-hashes',{archive:basename(path),sha256:sha(await readFile(path)),matched:Object.keys(expected).length,excluded:Object.keys(exclusions).length});
}
async function restore(a,archive,expected,label) {
  await a.click('#done-history');
  await a.until("!!$('#backup-0')&&!ui.busy&&!!$('#verify')");
  await a.click('#verify');
  await a.until("!ui.busy&&$('#verified').textContent.includes('校验通过')",70000);
  await shot(a,label+'-verified');
  await a.click('#recover');
  await a.click('#restore-confirm');
  await a.until("!ui.busy&&!!$('#open-restored')",70000);
  const out=await a.js("$('#dialog dd').textContent");
  assert.equal(dirname(out),dirname(archive));
  assert.notEqual(out,join(a.env.USERPROFILE,'.codex'));
  await verifySamples(out,{...expected,...Object.fromEntries(Object.keys(exclusions).map(k=>[k,null]))});
  assert.deepEqual((await readdir(out)).sort(),['archived_sessions','config.toml','history.jsonl','sessions']);
  await shot(a,label+'-restored');
  await a.key('Escape',27);
  await a.click('#done');
  await ready(a);
  record('restore-independent',{label,archive:basename(archive),output:basename(out),files:Object.keys(expected).length,excluded:true});
}

await runCase('npm-failure',async()=>{
  // A real npm configuration error in a separate guest profile. The UI should keep
  // the installation and never enter a cleanup plan after a nonzero npm exit.
  const a=await appFor(async vars=>{
    await installNpm(vars,parentVersion,vars.NPM_CONFIG_PREFIX);
    await write(join(vars.USERPROFILE,'.codex','config.toml'),contents['config.toml']);
    const config=join(vars.USERPROFILE,'test.npmrc');
    await write(config,'offline=true\n');
    vars.NPM_CONFIG_USERCONFIG=config;
    vars.NPM_CONFIG_GLOBALCONFIG=config;
  });
  const spec=npmSpec(a.env.NPM_CONFIG_PREFIX,parentVersion);
  await confirm(a,spec,{expectError:/npm.*失败/i});
  await spec.pre();
  assert.equal(await a.js('ui.view'),'list');
  assert.ok(await a.js('!ui.preview'));
  assert.equal(await readFile(join(a.env.USERPROFILE,'.codex','config.toml'),'utf8'),contents['config.toml']);
  record('npm-error-retained',{shims:true,config:true,preview:false});
});
await runCase('npm',async()=>{
  const a=await appFor(async vars=>{
    const prefix=vars.NPM_CONFIG_PREFIX;
    for(const [name,data] of Object.entries(allFiles))await write(join(vars.USERPROFILE,'.codex',name),data);
    await installNpm(vars,parentVersion,prefix);
    await installNpm(vars,parentVersion,prefix,other);
  });
  const primary=a.env.NPM_CONFIG_PREFIX, secondary=join(a.env.LOCALAPPDATA,'npm');
  const root=join(a.env.USERPROFILE,'.codex'),backups=join(a.env.USERPROFILE,'Documents','AI Cleaner Backups');
  const archives=async()=> (await readdir(backups)).filter(n=>n.endsWith('.zip'));
  const spec=npmSpec(primary,parentVersion);
  assert.equal((await a.js('ui.apps')).filter(x=>x.aiProfile==='codex').length,1);
  await pick(a,spec);
  await visibleControls(a,['#search','#btn-refresh','#btn-uninstall','#btn-backup','#btn-settings','#btn-help','#btn-scan'],'software');
  await shot(a,'software');
  if(job.version==='0.5.0'){
    await a.click('#st-version');
    await a.until("!!$('#help-close')&&$('#product-description').textContent==='卸载 AI 工具'");
    await shot(a,'about');
    await a.click('#help-close');
    await ready(a);
  }
  await cancel(a,spec);
  await pick(a,spec);
  await a.click('#btn-backup');
  await a.until("ui.view==='preview'&&!ui.busy");
  assert.ok(await a.js("ui.preview.result.backupOnly&&ui.preview.result.items.every(r=>!r.selectable)"));
  assert.equal(await a.js('ui.preview.result.items.filter(i=>i.backup).length'),4);
  await shot(a,'backup-preview');
  await a.click('#commit');
  await a.until("ui.view==='done'&&!ui.busy");
  assert.match(await a.js("$('#finish-detail').innerText"),/已备份 4 个文件/);
  await verifySamples(root,allFiles);
  assert.equal((await archives()).length,1);
  const archive1=join(backups,(await archives())[0]);
  await verifyZip(archive1,contents);
  const current='# newer live config '+run+'\n';
  await writeFile(join(root,'config.toml'),current);
  await restore(a,archive1,contents,'backup');
  await verifySamples(root,{...allFiles,'config.toml':current});
  record('restore-did-not-overwrite',{updatedConfigRetained:true});
  const first=await readFile(archive1);
  await a.click('#btn-history');
  await a.until("!!$('#backup-0')&&!ui.busy");
  await gate();
  assert.ok(archive1.startsWith(a.dir+'\\'));
  try {
    await writeFile(archive1,first.subarray(0,Math.floor(first.length/2)));
    await a.click('#verify');
    await a.until("!ui.busy&&!$('#form-error').hidden");
    await a.click('#history-refresh');
    await a.until("!ui.busy&&$('#verify').disabled&&$('#recover').disabled");
    await shot(a,'invalid-zip');
    record('corrupt-zip-blocked',{recoverDisabled:true});
    await a.click('#history-close');
  } finally {
    await writeFile(archive1,first);
  }
  await verifyZip(archive1,contents);
  await confirm(a,spec,{
    mutate:async()=>installNpm(a.env,nextVersion,primary),expectError:/已变化|重新确认|已更改/
  });
  const upgraded=npmSpec(primary,nextVersion);
  await upgraded.pre();
  await installNpm(a.env,parentVersion,secondary);
  await a.js('reload()');
  await ready(a);
  const installed=(await a.js('ui.apps')).filter(x=>x.aiProfile==='codex');
  assert.equal(installed.length,2,'Two independent npm prefixes and no duplicate PATH shims expected');
  assert.ok(installed.every(x=>x.kind==='npm'));
  await confirm(a,upgraded);
  const off=await npmState(primary);
  assert.ok(!off.folder&&off.version===null&&off.shims.every(value=>!value)&&off.neighbour===parentVersion);
  assert.ok(await a.js("$('#commit').hidden&&ui.preview.result.items.every(i=>!i.selectable&&!i.backup)"));
  assert.match(await a.js('ui.preview.result.notice'),/共用/);
  await verifySamples(root,{...allFiles,'config.toml':current});
  await shot(a,'shared-prefix');
  record('shared-install-protected',{primary:off,secondary:await npmState(secondary),retained:true});
  await a.click('#cancel-preview');
  await ready(a);
  const last=npmSpec(secondary,parentVersion);
  await confirm(a,last);
  const state=await npmState(secondary);
  assert.ok(!state.folder&&state.version===null&&state.shims.every(value=>!value));
  assert.equal((await npmState(primary)).neighbour,parentVersion);
  record('npm-independent',{secondary:state,neighbourRetained:true});
  const eligible=await a.js('ui.preview.result.items.filter(i=>i.selectable).map(i=>i.namePart)');
  assert.deepEqual(eligible,['sessions','archived_sessions','history.jsonl','config.toml']);
  assert.ok(await a.js("ui.preview.result.items.every(i=>!['auth.json','models_cache.json'].includes(i.namePart)||(!i.selectable&&!i.backup))"));
  const defaults=await a.js("ui.preview.result.items.filter(item=>ui.preview.selected.has(item.id)).map(i=>i.namePart)");
  assert.deepEqual(defaults,['config.toml']);
  assert.ok(await a.js("ui.preview.result.items.filter(i=>i.category==='session'&&i.backup&&!i.defaultSelected).length===3"));
  record('session-defaults',{selected:defaults,kept:3});
  await shot(a,'session-defaults');
  const held=guest('lock','-Target',join(root,'config.toml')).then(result=>({result}),error=>({error}));
  try {
    for(let i=0;i<160&&!(await exists(join(base,'locked')));i++)await pause(100);
    assert.ok(await exists(join(base,'locked')),'Could not acquire exclusive fixture lock');
    await gate();
    await a.click('#commit');
    await a.until("ui.view==='done'&&!ui.busy",60000);
    const detail=await a.js("$('#finish-detail').innerText");
    assert.match(detail,/原文件已保留/);
    await shot(a,'locked-file');
    record('lock-stopped-cleanup',{detail:detail.slice(0,190)});
  } finally {
    await guest('unblock');
    const result=await held;
    if(result.error)throw result.error;
  }
  await verifySamples(root,{...allFiles,'config.toml':current});
  assert.equal((await archives()).length,1);
  assert.ok(!(await readdir(backups)).some(n=>n.endsWith('.partial')));
  await a.click('#again');
  await a.until("ui.view==='preview'&&!ui.busy");
  const configIndex=await a.js("ui.preview.result.items.findIndex(x=>x.namePart==='config.toml')");
  assert.ok(configIndex>=0);
  assert.ok(await a.js("ui.preview.selected.size===1&&ui.preview.selected.has(ui.preview.result.items["+configIndex+"].id)"));
  await a.click('#select-all');
  assert.equal(await a.js('ui.preview.selected.size'),4);
  await a.click('[data-item="'+configIndex+'"]');
  assert.equal(await a.js("$('#commit').textContent"),'备份并清理 3 项');
  const selectedRows=await a.js('ui.preview.result.items.filter(x=>ui.preview.selected.has(x.id))');
  assert.deepEqual(selectedRows.map(x=>x.namePart),['sessions','archived_sessions','history.jsonl']);
  for(const item of selectedRows)assert.equal(item.path,join(root,item.namePart));
  const expectedBytes=Object.entries(contents).filter(([name])=>name!=='config.toml').reduce((sum,[,data])=>sum+Buffer.byteLength(data),0);
  assert.equal(selectedRows.reduce((sum,x)=>sum+x.size,0),expectedBytes);
  assert.match(await a.js("$('#preview-notes').textContent"),/先备份会话和配置，校验通过后清理所选文件。/);
  await visibleControls(a,['#commit','#cancel-preview','#select-all'],'cleanup-confirm');
  await shot(a,'cleanup-confirm');
  await gate();
  await verifySamples(root,{...allFiles,'config.toml':current});
  assert.ok(root.startsWith(a.dir+'\\'));
  await a.click('#commit');
  await a.until("ui.view==='done'&&!ui.busy",90000);
  const detail=await a.js("$('#finish-detail').innerText");
  await visibleControls(a,['#done','#done-history','#done-open'],'cleanup-done');
  await shot(a,'cleanup-done');
  assert.match(detail,/实际清理 3 个文件/);
  assert.ok(detail.includes(await a.js('bytes('+expectedBytes+')')));
  assert.ok(detail.includes('未选中的 1 项已备份并保留'));
  const remaining={...exclusions,'config.toml':current};
  for(const name of Object.keys(contents))if(name!=='config.toml')remaining[name]=null;
  await verifySamples(root,remaining);
  const both=await archives();
  assert.equal(both.length,2);
  const archive2=join(backups,both.find(file=>file!==basename(archive1)));
  assert.ok(detail.includes(basename(archive2))&&detail.includes(backups));
  const newer={...contents,'config.toml':current};
  await verifyZip(archive2,newer);
  await a.click('#done-open');
  const opened=await guest('check-folder','-Target',backups);
  assert.ok(opened.opened);
  record('backup-directory-opened',opened);
  await a.cdp('Page.bringToFront').catch(()=>{});
  await restore(a,archive2,newer,'cleanup');
  await verifySamples(root,remaining);
  assert.equal(sha(await readFile(archive1)),sha(first));
  record('cleanup-independent',{selected:3,removedFiles:3,bytes:expectedBytes,backedUp:4,retained:4,recovered:4,firstArchivePreserved:true});
});
if(job.mode==='keyboard'){
  // Wait for input on the VM console. This test never injects keyboard
  // events and never launches an uninstall or a backup.
  await runCase('keyboard',async()=>{
    const a=await appFor(async vars=>{
      await write(join(vars.NPM_CONFIG_PREFIX,'node_modules','@openai','codex','package.json'),
        JSON.stringify({name:'@openai/codex',version:'0.172.0'}));
    });
    const expected=await a.js("ui.apps.filter(x=>x.kind==='npm'&&x.name==='@openai/codex')");
    assert.equal(expected.length,1);
    const target=expected[0];
    assert.equal(target.installLocation.toLowerCase(),join(a.env.NPM_CONFIG_PREFIX,'node_modules','@openai','codex').toLowerCase());
    assert.equal(target.version,'0.172.0');
    assert.equal(await a.js("document.title"),'AI Cleaner · 卸载 AI 工具');
    await a.cdp('Page.bringToFront');
    await a.js(`(()=>{
      window._labKeys=[];
      window._labReload=0;
      document.addEventListener('keydown',e=>{
        if(!e.isTrusted)return;
        if(e.ctrlKey&&e.key.toLowerCase()==='f')_labKeys.push('Ctrl+F');
        if(['ArrowDown','F5','Escape'].includes(e.key))_labKeys.push(e.key);
      },true);
      new MutationObserver(()=>_labReload++).observe($('#btn-refresh'),{attributes:true,attributeFilter:['disabled']});
      return true
    })()`);
    record('keyboard-ready',{run,search:'codex',sample:target.name,version:target.version});
    await a.until("$('#search').value.toLowerCase()==='codex'&&!!selectedApp()&&document.activeElement.id==='scroll-list'",120000);
    assert.equal((await selected(a)).id,target.id);
    assert.equal(await a.js("ui.visible.length"),1);
    assert.deepEqual(await a.js('window._labKeys'),['Ctrl+F','ArrowDown']);
    await shot(a,'keyboard-found');
    record('keyboard-picked',{sample:target.name,exact:true,focused:true});
    await a.until("window._labKeys.includes('F5')&&window._labReload>=2&&!ui.loading",120000);
    assert.equal((await selected(a)).id,target.id);
    assert.equal((await selected(a)).actionToken,target.actionToken);
    assert.equal(await a.js("$('#search').value.toLowerCase()"),'codex');
    assert.ok(await a.js("!$('#dialog').open&&ui.view==='list'&&document.activeElement.id==='scroll-list'"));
    record('keyboard-refreshed',{query:true,selected:true,token:true});
    await a.until("window._labKeys.includes('Escape')&&!$('#search').value&&document.activeElement.id==='search'",120000);
    const keys=await a.js('window._labKeys');
    assert.deepEqual(keys,['Ctrl+F','ArrowDown','F5','Escape']);
    await ready(a);
    assert.ok(await a.js("ui.visible.length===ui.apps.length&&ui.visible.length>1"));
    assert.equal((await selected(a)).id,target.id);
    // Record the unfiltered list with the selected application and keyboard focus.
    // Keep the pointer away from item tooltips during the native capture.
    await a.cdp('Input.dispatchMouseEvent',{type:'mouseMoved',x:2,y:2});
    await shot(a,'software');
    assert.equal(await a.js("document.activeElement.id"),'search');
    record('keyboard-complete',{keys,cleared:true,focus:'search'});
  });
}
if(job.mode==='extended'){
  const {exerciseExtended}=await import('./extended.mjs');
  await exerciseExtended({run,runCase,appFor,guest,write,record,shot,ready,gate});
}
if(job.mode==='storage'){
  const {exerciseStorage}=await import('./storage.mjs');
  await exerciseStorage({runCase,appFor,guest,write,record,shot,ready,gate});
}
await runCase('non-targets',async()=>{
  const after=await guest('catalog');
  const present=new Set(after.map(item=>item.digest));
  const removed=catalogBefore.filter(x=>!present.has(x)).length;
  const additions=after.filter(item=>!catalogBefore.includes(item.digest)).map(item=>item.label);
  record('other-registrations',{before:catalogBefore.length,after:after.length,removed,added:additions.length,additions});
  assert.equal(removed,0);
});
record('summary',{version:job.version,passed:records.filter(x=>x.name==='pass').length,failed});
await writeFile(join(report,'events.json'),JSON.stringify(records,null,2));
if(failed)process.exitCode=1;
