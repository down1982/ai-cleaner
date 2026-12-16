// Local read-only measurement. Only counts and timings are printed.
import {launch,write,pause,root} from './harness.mjs';
import {join,resolve} from 'node:path';
import {mkdir} from 'node:fs/promises';
import assert from 'node:assert/strict';
const exe=resolve(process.argv[2]),n=Number(process.argv[3]||3);
const reuse=process.argv.includes("--reuse-webview");
const typeAhead=process.argv.includes('--search-codex');
const other=process.argv.find(x=>x.startsWith('--compare='))?.slice(10);
const bins=other?[exe,resolve(other)]:[exe];
assert.ok(n>=1&&n<=12&&Number.isInteger(n));
async function fixture(dir,index) {
  const home=join(dir,'sample'),local=join(home,'AppData','Local'),roaming=join(home,'AppData','Roaming');
  await mkdir(join(home,'Documents'),{recursive:true});
  await mkdir(roaming,{recursive:true});
  await write(join(local,'AICleaner','config.json'),JSON.stringify({backupDir:join(home,'Documents','AI Cleaner Backups'),autoUpdateRules:false}));
  return {USERPROFILE:home,HOME:home,APPDATA:roaming,LOCALAPPDATA:local,WEBVIEW2_USER_DATA_FOLDER:join(reuse?root:local,'wv-'+index),
    CODEX_HOME:null,CLAUDE_CONFIG_DIR:null,NPM_CONFIG_USERCONFIG:null,NPM_CONFIG_GLOBALCONFIG:null};
}
for(let i=1;i<=n;i++)for(const index of (i%2?bins.map((_,k)=>k):bins.map((_,k)=>k).reverse())){
  const a=await launch(bins[index],dir=>fixture(dir,index),{timeout:60000});
  try {
    const start=await a.until("ui.apps.length>0&&!!document.querySelector('#list-rows tr')");
    const firstCount=await a.js('ui.apps.length');
    let selection=null;
    if(typeAhead){
      // Only exercise filtering, arrows and refresh. Do not open an action dialog.
      await a.cdp('Emulation.setFocusEmulationEnabled',{enabled:true});
      await a.js('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(()=>done(true))))');
      await a.click('#search');
      await a.cdp('Input.insertText',{text:'Codex'});
      assert.equal(await a.js("$('#search').value"),'Codex');
      await a.until("!ui.loading||ui.visible.some(a=>a.aiProfile==='codex')",65000);
      assert.ok(await a.js("ui.visible.some(a=>a.aiProfile==='codex')"),'This optional check requires Codex');
      await a.js(`window._qaArrow=[];
        document.addEventListener('keydown',e=>{if(e.key==='ArrowDown')window._qaArrow.push({
          focus:document.activeElement.id,rows:ui.visible.length,loading:ui.loading,composing:e.isComposing
        })},true);true`);
      await a.js('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(()=>done(true))))');
      await a.key('ArrowDown',40);
      for(let t=0;t<20&&!(await a.js('!!selectedApp()'));t++)await pause(30);
      if(!(await a.js('!!selectedApp()'))){
        const observed=await a.js("({events:window._qaArrow,focus:document.activeElement.id,rows:ui.visible.length,loading:ui.loading})");
        throw Error('Arrow did not select an installation. '+JSON.stringify(observed));
      }
      selection=await a.js(`({id:selectedApp()?.id,loading:ui.loading,protected:!ui.loading||
        (!selectedApp()?.actionToken&&$('#btn-uninstall').disabled&&$('#btn-backup').disabled&&$('#btn-scan').disabled)})`);
      assert.ok(selection.id&&selection.protected,'Selection during inventory is for viewing only');
    }
    const listedMs=await a.until("!ui.loading||ui.apps.some(x=>x.kind==='msix')",65000);
    const list=await a.js(`({count:ui.apps.length,checking:ui.loading,
      blocked:!ui.loading||ui.apps.every(x=>!x.actionToken&&(x.kind!=='msix'||!x.canUninstall))&&$('#btn-uninstall').disabled,
      title:document.title,version:ui.version})`);
    if(list.version==='0.5.0'||typeAhead){
      assert.equal(list.title,'AI Cleaner · 卸载 AI 工具');
      assert.ok(list.blocked,'A preview must not grant removal permissions');
    }
    const end=await a.until("!ui.loading&&!ui.rulesChanged&&ui.apps.length>0",65000);
    const data=await a.js(`({version:ui.version,total:ui.apps.length,sources:['app','msix','npm','cli'].map(k=>[k,ui.apps.filter(x=>x.kind===k).length]),
    ai:ui.apps.filter(x=>x.aiProfile).length,partial:ui.partial.length,offline:ui.config?.autoUpdateRules===false,fail:!!ui.error})`);
    assert.ok(data.offline&&!data.fail&&data.version);
    assert.equal(list.count,data.total,'A visible store list must already contain the entire inventory');
    const known=await a.js("['msix','cli','npm'].map(kind=>ui.apps.filter(x=>x.aiProfile==='codex'&&x.kind===kind).length)");
    if(typeAhead){
      assert.equal(await a.js("$('#search').value"),'Codex');
      assert.ok(await a.js("ui.visible[Number(document.querySelector('tr[aria-selected=true]')?.dataset.index)]?.id===selectedApp()?.id"));
      assert.ok(await a.js("selectedApp()?.id")===selection.id,'Search selection changed after inventory');
      assert.ok(await a.js("selectedApp().actionToken.length===64&&!$('#dialog').open"));
      assert.ok(await a.js("ui.apps.filter(x=>x.aiProfile==='codex').every(x=>ui.visible.some(y=>y.id===x.id))"));
    }
    let refreshMs=null;
    if(i===n){
      await a.cdp('Emulation.setFocusEmulationEnabled',{enabled:true});
      if(!typeAhead){
        await a.click('#search');
        await a.cdp('Input.insertText',{text:'Codex'});
      }
      const identity=await a.js("ui.apps.map(a=>a.id+'|'+a.actionToken).sort()");
      await a.js("window._aicChanges=0; new MutationObserver(()=>window._aicChanges++).observe($('#btn-refresh'),{attributes:true,attributeFilter:['disabled']});true");
      const before=a.elapsed();
      await a.key('F5',116);
      await a.until("window._aicChanges>0",10000);
      await a.until("!ui.loading&&!ui.rulesChanged&&ui.apps.length>0",65000);
      refreshMs=a.elapsed()-before;
      assert.ok(JSON.stringify(await a.js("ui.apps.map(a=>a.id+'|'+a.actionToken).sort()"))===JSON.stringify(identity),'refresh changed inventory');
      assert.equal(await a.js("$('#search').value"),'Codex');
    }
    if(typeAhead)assert.ok(await a.js("selectedApp()?.id")===selection.id,'Refresh changed the selected installation');
    assert.deepEqual(a.errors,[]);
    console.log(JSON.stringify({i,boot:a.boot,firstMs:start,firstCount,listedMs,listedCount:list.count,checking:list.checking,typedWhileLoading:selection?.loading,readyMs:end,refreshMs,webview:reuse&&i>1?'reused':'fresh',codexBySource:known,...data}));
  } finally {await a.stop()}
  await pause(550);
}
