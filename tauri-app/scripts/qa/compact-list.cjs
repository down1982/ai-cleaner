// Run with playwright-core in NODE_PATH. No native IPC or real uninstall calls.
'use strict';
const assert = require('node:assert/strict');
const path = require('node:path');
const fs = require('node:fs');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright-core');

function stub(version) {
  const names=['Antigravity','Blender','ChatGPT','Claude','Codex','DBeaver','Docker Desktop',
    'GarageBand','Godot','Microsoft Edge','Obsidian','OBS Studio','Plume','PyCharm','Safari',
    'T3 Code (Nightly)','Unity Editor','Unity Hub','Visual Studio Code'];
  const ids={'OBS Studio':'com.obsproject.obs-studio',Safari:'com.apple.Safari',
    GarageBand:'com.apple.garageband10','Unity Editor':'com.unity3d.unityeditor5.x|6000.6.11f1'};
  const apps=names.concat(Array.from({length:80},(_,i)=>'Workspace Tool '+(i+1))).map((name,i)=>({
    name,id:'macapp|'+(ids[name]||'example.'+i),kind:'app',publisher:['Example Labs','Studio','Open Source'][i%3],
    installType:'macOS 应用 (.app)',installLocation:'/Applications/'+name+'.app',version:'1.'+i+'.0',
    canUninstall:name!=='Safari',sizeKb:i?i*53911:0,actionToken:'fixture-'+i,installDate:'2026-12-10',
    aiProfile:[0,2,3,4,15].includes(i)?name.toLowerCase():null,backupProfile:i===4?'codex':null
  }));
  apps[1].id='win32|Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Blender';
  apps[1].installType='Windows';
  apps[1].name='Blender 1.1.0';
  const items=Array.from({length:60},(_,i)=>{
    const category=['cache','session','config','runtime','skill'][i%5];
    return {id:'row-'+i,owner:i===2?'受保护的工作区':'测试文件',kind:'dir',category,
      title:category+' '+i,subtitle:'本地测试目录',fileCount:2,size:105000+i,
      path:'/Applications/Example/'+category+'/'+i,selectable:i!==2,defaultSelected:i===0,
      backup:i!==2,actionKind:i===2?'protected':'delete',lineageTag:i===1?'copied':null};
  });
  window.calls=[];
  window.__TAURI__={
    event:{listen:()=>{}},app:{getVersion:async()=>version},core:{
      Channel:class {},
      invoke:async(cmd,args)=>{
        window.calls.push(cmd);
        switch(cmd) {
          case 'list_inventory': return {apps,win32Complete:true,msixComplete:true,npmComplete:true};
          case 'config_warning':case 'rule_status':case 'discard_preview':return null;
          case 'get_config':return {autoUpdateRules:false,backupDir:'/Backups'};
          case 'helper_status':return {installed:true,authorized:true,message:'授权已启用'};
          case 'app_icons':return {};
          case 'list_backups':
            if(window.readingZip)throw Error('overlapping read');
            return {directory:'/Backups',total:1,records:[{name:'test.zip',app:'Sample',token:'zip',
              groups:['测试'],created:1798012320000,expandedBytes:24,files:2,size:64,schema:2}]};
          case 'list_backup_entries':{
            if(window.readingZip)throw Error('overlapping entries');
            window.readingZip=true;
            await new Promise(done=>setTimeout(done,280));
            window.readingZip=false;
            const entries=['one.txt','two.txt'].filter(f=>!args.filter||f.includes(args.filter)).map(entry=>({entry,size:12}));
            return {entries,total:2,matched:entries.length,matchedBytes:12*entries.length};
          }
          case 'one_click_uninstall':{
            if(args.previewToken===null){
              if (window.previewError) throw Error('启动任务无法核对');
              return {appId:args.appId,running:2,token:'qa-stamp',blocked:window.blocked,
                entries:[{path:'/Applications/OBS.app',kind:'bundle',reason:'应用本体'},
                  {path:'/Users/demo/Library/Preferences/com.example.obs.plist',kind:'archive',reason:'已确认的应用偏好设置'},
                  {path:'/Users/demo/.local/bin/shared-python',kind:'keep',reason:'其他命令仍引用此运行环境'}]};
            }
            if(args.previewToken!=='qa-stamp'||args.appId!=='macapp|com.obsproject.obs-studio')throw Error('unapproved selection');
            window.executions=(window.executions||0)+1;
            return {appName:'OBS Studio',quarantine:'/private/tmp/sample',isolated:1,stoppedJobs:1,
              warnings:[],cleanedFiles:3,retained:[['/Users/demo/.local/bin/shared-python','正在使用']]};
          }
          case 'audit_ecosystem':return {scannedApps:5,apps:[],orphans:[],totalOrphanBytes:0,totalCacheBytes:0,totalSessionBytes:0,
            totalLineageItems:0,totalCacheItems:0,totalSessionItems:0,orphanCount:0,durationMs:14};
          case 'scan_in_app':case 'prepare_backup':case 'scan_leftovers':
            return {planId:cmd==='scan_leftovers'?0:23,backupOnly:cmd==='prepare_backup',
              inApp:cmd==='scan_in_app',items:cmd==='scan_leftovers'&&window.calls.includes('run_uninstall')?[]:items,
              zipName:'Example-20261223-142500.zip',backupDir:'/Users/example/Library/Application Support/AI Cleaner/Backups'};
          case 'run_uninstall':return {exitCode:0};
          default:throw Error('unexpected mocked IPC: '+cmd);
        }
      }
    }
  };
}
async function main(){
  const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM||undefined});
  const output=process.env.QA_OUT;
  const source=process.env.QA_UI||path.resolve(__dirname,'../../src');
  const failures=[];
  try {
    const page=await browser.newPage({viewport:{width:1120,height:720}});
    page.setDefaultTimeout(4000);
    page.on('pageerror',error=>failures.push(error.message));
    await page.addInitScript(stub, require('../../package.json').version);
    await page.goto(pathToFileURL(path.join(source,'index.html')).href);
    await page.waitForSelector('#list-rows tr');
    const shot=async name=>{if(output) {fs.mkdirSync(output,{recursive:true});await page.screenshot({path:path.join(output,name+'.png')});}};
    const search=page.locator('#search');
    const visible=selector=>page.locator(selector).isVisible();
    const focus=()=>page.evaluate(()=>document.activeElement.id);
    const fits=async selectors=>assert.deepEqual(await page.evaluate(selectors=>{
      const bad=[];
      for(const el of document.querySelectorAll(selectors)){
        const r=el.getBoundingClientRect();
        if(!r.width||!r.height)continue;
        const outside=el.tagName!=='TABLE' && (r.top<-.5||r.bottom>innerHeight+.5);
        if(r.left<-.5||r.right>innerWidth+.5||outside||el.scrollWidth>el.clientWidth+2)bad.push(el.id||el.className||el.tagName);
      }
      return bad;
    },selectors),[]);
    const select=async name=>{await search.fill(name);await search.press('ArrowDown');};
    await shot('list');
    await select('Codex');
    await shot('selected');
    if(process.env.QA_BASELINE)return;
    await page.click('#btn-settings');
    await page.waitForSelector('#settings-cancel');
    const isMac=await page.evaluate(()=>IS_MAC);
    assert.equal(await page.evaluate(()=>window.calls.includes('helper_status')),isMac);
    assert.equal((await page.innerText('#dialog')).includes('系统目录清理授权'),isMac);
    await page.click('#settings-cancel');
    await search.fill('Microsoft');
    assert.equal(await page.locator('#list-rows tr').count(),1);
    await search.fill('Blender');
    assert.equal(await page.locator('#list-rows .name-cell .clip').textContent(),'Blender');
    await select('Codex');
    assert.equal(await visible('#btn-backup'),true);
    await page.click('#btn-backup');
    await page.waitForSelector('#view-preview');
    assert.equal(await page.textContent('#commit'),'只备份');
    await page.keyboard.press('Escape');
    await page.waitForSelector('#view-list');
    await search.fill('not-in-list');
    assert.equal(await visible('#pane'),false);
    assert.equal(await page.isDisabled('#btn-uninstall'),true);
    await page.click('#reset-search');
    assert.equal(await focus(),'search');
    await page.click('[data-tab="ai"]');
    assert.equal(await page.locator('#list-rows tr').count(),5);
    await page.click('[data-tab="backup"]');
    assert.equal(await page.locator('#list-rows tr').count(),1);
    await page.click('[data-tab="all"]');
    await page.click('[data-sort="sizeKb"]');
    assert.equal(await page.locator('#list-head [aria-sort="descending"] button').getAttribute('data-sort'),'sizeKb');
    await page.click('[data-sort="name"]');
    await page.click('#sw-0');
    await page.keyboard.press('End');
    assert.ok(await page.evaluate(()=>document.querySelector('#scroll-list').scrollTop>0));
    await page.keyboard.press('Home');
    await page.locator('#scroll-list').hover();
    await page.mouse.wheel(0,900);
    await page.waitForFunction(()=>document.querySelector('#scroll-list').scrollTop>400);
    await page.keyboard.press('Escape');
    assert.equal(await visible('#pane'),false);
    await select('Safari');
    assert.match(await page.innerText('#pane'),/Apple 应用保护/);
    await page.keyboard.press('Delete');
    assert.equal(await visible('#dialog'),false);
    await select('GarageBand');
    await page.keyboard.press('Delete');
    assert.equal(await page.textContent('#uninstall-confirm'),'移入废纸篓');
    assert.equal(await focus(),'uninstall-cancel');
    await page.keyboard.press('Enter');
    assert.equal(await visible('#dialog'),false);
    await select('com.obsproject.obs-studio');
    assert.equal(await page.locator('#list-rows tr').count(),1);
    await page.dblclick('#sw-0');
    assert.equal(await focus(),'uninstall-cancel');
    await page.click('#uninstall-scope summary');
    await page.waitForSelector('.scope-row');
    assert.match(await page.innerText('#oneclick-status'),/保留 1 项/);
    assert.match(await page.innerText('#uninstall-scope'),/其他命令/);
    await shot('uninstall');
    assert.ok(!await page.evaluate(()=>window.calls.includes('run_uninstall')));
    await page.keyboard.press('Escape');
    assert.equal(await page.evaluate(()=>window.executions||0),0);
    await page.evaluate(()=>{window.blocked='共享安装，已停止'});
    await page.click('#btn-uninstall');
    await page.waitForSelector('#oneclick-status .error');
    assert.ok(await page.isDisabled('#uninstall-confirm'));
    await page.keyboard.press('Escape');
    await page.evaluate(()=>{window.blocked=null;window.previewError=true;});
    await page.click('#btn-uninstall');
    await page.waitForSelector('#oneclick-status.error');
    assert.ok(await page.isDisabled('#uninstall-confirm'));
    await page.keyboard.press('Escape');
    await page.evaluate(()=>{window.previewError=false;});
    await page.setViewportSize({width:880,height:400});
    await page.click('#btn-uninstall');
    await page.waitForSelector('#uninstall-confirm:enabled');
    await fits('#dialog,#dialog .foot,#uninstall-confirm');
    await page.click('#uninstall-confirm');
    await page.waitForSelector('#oneclick-done');
    assert.equal(await page.evaluate(()=>window.executions),1);
    assert.match(await page.innerText('#dialog'),/隔离 1 项/);
    await shot('oneclick-result');
    await page.click('#oneclick-done');
    await page.waitForFunction(()=>!ui.rulesChanged&&!ui.loading);
    await search.fill('');
    for(const [width,height] of [[880,400],[1120,720],[1440,900],[1920,1080]]){
      await page.setViewportSize({width,height});
      await page.click('#search');
      await page.keyboard.press('ArrowDown');
      await page.keyboard.press('Home');
      await page.keyboard.press('ArrowDown');
      await fits('.inventory-bar,.tools,.filters,.search,#pane,.action-line,.status,#scroll-list,#software');
      await shot('app-'+width);
      await select('Codex');
      await page.click('#btn-scan');
      await page.waitForSelector('#view-preview');
      await fits('#view-preview .toolbar,#preview-filters,.preview-tools,.file-list,#archive,#view-preview .foot,#commit');
      await page.click('[data-pick-caches]');
      assert.equal(await page.locator('#file-rows input:checked').count(),12);
      await page.click('[data-pfilter="session"]');
      assert.match(await page.innerText('#preview-notes'),/筛选外/);
      await page.click('[data-clear-sel]');
      assert.equal(await page.isDisabled('#commit'),true);
      await page.check('#select-all');
      assert.equal(await page.locator('#file-rows input:checked').count(),12);
      await page.click('[data-pfilter="all"]');
      await page.check('#select-all');
      assert.equal(await page.locator('#file-rows input:checked').count(),59);
      assert.equal(await page.isDisabled('input[data-item="2"]'),true);
      await page.check('#opt-skip-cache-backup');
      assert.match(await page.innerText('#preview-notes'),/不备份/);
      assert.equal(await page.innerText('#commit'),'清理 59 项');
      await page.uncheck('#opt-skip-cache-backup');
      assert.equal(await page.innerText('#commit'),'备份并清理 59 项');
      await page.check('#opt-skip-cache-backup');
      await fits('#view-preview .foot,#preview-notes,#export-md,#commit');
      await shot('preview-'+width);
      await page.fill('#preview-search','no match here');
      assert.equal(await page.isDisabled('#select-all'),true);
      await page.click('#cancel-preview');
      await search.fill('');
    }
    await page.click('#btn-audit');
    await page.waitForSelector('#audit-tab-body');
    await shot('audit');
    await page.keyboard.press('Escape');
    await select('Blender');
    await page.click('#btn-uninstall');
    await page.click('#uninstall-confirm');
    await page.waitForSelector('#no-files');
    assert.match(await page.innerText('#no-files'),/未发现/);
    assert.equal(await visible('#commit'),false);
    await page.click('#cancel-preview');
    await page.waitForSelector('#view-list');
    assert.equal(await page.evaluate(()=>window.calls.filter(x=>x==='run_uninstall').length),1);
    await page.setViewportSize({width:1120,height:530});
    await page.evaluate(()=>{
      const sample=ui.apps[0];
      const managers=['winget','scoop','yarn','pnpm','bun'];
      publishInventory(managers.map((kind,i)=>({...sample,kind,
        name:i<2?'Claude Code':'@anthropic-ai/claude-code',id:kind+'|fixture|claude',
        installType:['WinGet · 用户','Scoop · 用户','yarn 全局包','pnpm 全局包','bun 全局包'][i],
        publisher:'Anthropic',version:'2.1.107',installLocation:'C:\\QA\\工具\\'+kind,
        canUninstall:i!==1,actionToken:'fixture-'+i,aiProfile:'claude',backupProfile:'claude'})));
    });
    await search.fill('Claude Code');
    assert.equal(await page.locator('#list-rows tr').count(),5);
    await page.locator('#sw-0').click();
    await shot('windows-managers');
    await select('scoop');
    assert.ok(!await visible('#btn-uninstall'));
    assert.match(await page.innerText('#pane'),/未核实管理器/);
    await select('yarn');
    await page.click('#btn-uninstall');
    assert.match(await page.innerText('#dialog'),/Yarn Classic.*共用配置/);
    assert.equal(await focus(),'uninstall-cancel');
    await page.keyboard.press('Escape');
    // Check the other OS without installing a helper or invoking native IPC.
    await page.click('#btn-history');
    await page.click('#recover');
    await page.waitForFunction(()=>window.readingZip);
    await page.click('#restore-cancel');
    await page.waitForSelector('#recover');
    await page.click('#recover');
    await page.waitForFunction(()=>window.readingZip);
    await page.fill('#restore-filter','one');
    assert.ok(await page.isDisabled('#restore-confirm'));
    await page.waitForSelector('#restore-confirm:enabled');
    assert.match(await page.innerText('#restore-entry-rows'),/one.txt/);
    assert.doesNotMatch(await page.innerText('#restore-entry-rows'),/two.txt/);
    await page.check('input[value="inplace"]');
    await page.check('#restore-inplace-ack');
    await page.fill('#restore-filter','two');
    assert.ok(!await page.isChecked('#restore-inplace-ack'));
    await page.waitForFunction(()=>document.querySelector('#restore-entry-rows').innerText.includes('two.txt'));
    assert.ok(await page.isDisabled('#restore-confirm'));
    assert.ok(!await page.evaluate(()=>window.calls.includes('restore_backup')));
    await page.keyboard.press('Escape');
    await page.addInitScript(platform=>Object.defineProperty(navigator,'platform',{value:platform}),isMac?'Win32':'MacIntel');
    await page.reload();
    await page.waitForSelector('#list-rows tr');
    await page.click('#btn-settings');
    await page.waitForSelector('#settings-cancel');
    assert.equal(await page.evaluate(()=>window.calls.includes('helper_status')),!isMac);
    assert.equal((await page.innerText('#dialog')).includes('系统目录清理授权'),!isMac);
    await page.click('#settings-cancel');
    assert.deepEqual(failures,[]);
    console.log('PASS compact list, keyboard, scope, selection, preview, empty state, 4 viewports');
  } finally {await browser.close();}
}
main().catch(e=>{console.error(e);process.exitCode=1;});
