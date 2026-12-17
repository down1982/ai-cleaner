// Read-only HTTPS checks + isolated, synthetic caches. No signing material,
// changes to the real user's profile or mutation of the deployed API.
import {launch,write,root} from './harness.mjs';
import {readFile,mkdir} from 'node:fs/promises';
import {join,resolve} from 'node:path';
import {createHash} from 'node:crypto';
import assert from 'node:assert/strict';

const exe=resolve(process.argv[2]);
const current=JSON.parse(await readFile(new URL('../../package.json',import.meta.url),'utf8')).version;
const sha256=bytes=>createHash('sha256').update(bytes).digest('hex');
const stage=join(root,'webview');
const begin=async (cache=null,offline=false)=>{
  const app=await launch(exe,async dir=>{
    const home=join(dir,'profile'),local=join(home,'AppData','Local'),appdata=join(home,'AppData','Roaming');
    await mkdir(join(home,'Documents'),{recursive:true});
    await mkdir(appdata,{recursive:true});
    await write(join(local,'AICleaner','config.json'),JSON.stringify({
      backupDir:join(home,'Documents','AI Cleaner Backups'),scanHidden:true,autoUpdateRules:!offline
    }));
    if(cache)await write(join(local,'AICleaner','rules-v1','catalog.json'),JSON.stringify(cache));
    return {USERPROFILE:home,HOME:home,LOCALAPPDATA:local,APPDATA:appdata,WEBVIEW2_USER_DATA_FOLDER:stage,
      CODEX_HOME:null,CLAUDE_CONFIG_DIR:null,NPM_CONFIG_USERCONFIG:null,NPM_CONFIG_GLOBALCONFIG:null,
      ...(offline?{HTTPS_PROXY:'http://127.0.0.1:1',ALL_PROXY:'http://127.0.0.1:1',NO_PROXY:'127.0.0.1,localhost'}:{})};
  },{timeout:60000});
  try{
    await app.cdp('Emulation.setFocusEmulationEnabled',{enabled:true});
    await app.until("!ui.loading&&!!ui.rules&&ui.apps.length>0&&!ui.rulesChanged",70000);
    assert.equal(await app.js("ui.version"),current);
    assert.deepEqual(await app.js("ui.partial"),[]);
    assert.equal(await app.js("ui.config.autoUpdateRules"),!offline);
    return app;
  }catch(error){await app.stop();throw error}
};
const catalogPath=a=>join(a.env.LOCALAPPDATA,'AICleaner','rules-v1','catalog.json');
const count=a=>a.js("({apps:ui.apps.length,ai:ui.apps.filter(x=>x.aiProfile).length,usable:ui.apps.filter(x=>x.backupProfile).length})");
const online=await begin();
let cache,release;
try {
  await online.until("!!ui.rules.revision&&!ui.loading&&!ui.rulesChanged",30000);
  release=await online.js('ui.rules.revision');
  cache=JSON.parse(await readFile(catalogPath(online),'utf8'));
  const meta=JSON.parse(cache.manifest.signed);
  assert.equal(meta.revision,release);
  assert.equal(sha256(cache.bundle),meta.sha256);
  console.log(JSON.stringify({rules:'live',revision:release,...await count(online)}));
  await online.click('#st-version');
  assert.equal(await online.js("$('#product-description').textContent"),'卸载 AI 工具');
  await online.click('#check-client');
  await online.until("!ui.busy&&(!!$('#update-save')||!!$('#client-status')?.textContent)",30000);
  const message=await online.js("$('#client-status')?.textContent||'更新可用'");
  assert.match(message,/暂未找到.*更新清单|当前已是最新版本|更新可用/);
  console.log(JSON.stringify({client:current,channel:message,noDownload:true}));
  assert.deepEqual(online.errors,[]);
}finally{await online.stop()}

for(const kind of ['cached','bad-signature','changed-catalog','empty']){
  const copy=structuredClone(cache);
  if(kind==='bad-signature')copy.manifest.signature='00'.repeat(64);
  if(kind==='changed-catalog')copy.bundle+=' ';
  const app=await begin(kind==='empty'?null:copy,true);
  try{
    const expected=kind==='cached'?release:null;
    assert.equal(await app.js('ui.rules.revision'),expected);
    const sizes=await count(app);
    assert.ok(sizes.apps>0&&sizes.ai>0);
    await app.js('new Promise(done=>requestAnimationFrame(()=>requestAnimationFrame(()=>done(true))))');
    await app.click('#btn-settings');
    await app.until("$('#dialog').open&&!!$('#check-rules')",5000);
    await app.click('#check-rules');
    await app.until("!ui.busy&&$('#check-message').textContent.includes('本地规则')",20000);
    await app.click('#settings-cancel');
    await app.until('!ui.loading&&!ui.rulesChanged');
    assert.equal(await app.js('ui.rules.revision'),expected);
    assert.deepEqual(await count(app),sizes);
    if(kind==='cached')assert.deepEqual(JSON.parse(await readFile(catalogPath(app),'utf8')),cache);
    assert.deepEqual(app.errors,[]);
    console.log(JSON.stringify({rules:kind,blocked:true,revision:expected,...sizes}));
  }finally{await app.stop()}
}
