// Imported only by the isolated VM driver on a storage test disc.
// These cases use a synthetic prefix and invoke "只备份", never an uninstaller.
import assert from 'node:assert/strict';
import {createHash,randomBytes} from 'node:crypto';
import {createReadStream} from 'node:fs';
import {readFile,readdir,stat} from 'node:fs/promises';
import {join,dirname} from 'node:path';

const hashFile=async path=>{
  const digest=createHash('sha256');
  for await (const chunk of createReadStream(path))digest.update(chunk);
  return digest.digest('hex');
};

export async function exerciseStorage({runCase,appFor,guest,write,record,shot,ready,gate}){
  const pkg='@openai/codex',config='# test profile\n',conversation='{"qa":true}\n';
  async function prepare(){
    const a=await appFor(async ({USERPROFILE:home,NPM_CONFIG_PREFIX:prefix})=>{
      await write(join(prefix,'node_modules',pkg,'package.json'),JSON.stringify({name:pkg,version:'0.172.0'}));
      await write(join(home,'.codex','config.toml'),config);
      await write(join(home,'.codex','sessions','标记.jsonl'),conversation);
    });
    const home=a.env.USERPROFILE;
    assert.equal(home,join(a.dir,'测试用户'));
    const root=join(home,'.codex'),backups=join(home,'Documents','AI Cleaner Backups');
    const unchanged=async()=>{
      assert.equal(await readFile(join(root,'config.toml'),'utf8'),config);
      assert.equal(await readFile(join(root,'sessions','标记.jsonl'),'utf8'),conversation);
    };
    const preview=async()=>{
      await ready(a);
      await a.click('[data-tab=backup]');
      const row=await a.js("ui.visible.findIndex(p=>p.kind==='npm'&&p.name==='@openai/codex')");
      assert.ok(row>=0);
      await a.click('#sw-'+row);
      const selected=await a.js('selectedApp()');
      assert.equal(selected.name,pkg);
      assert.equal(selected.installLocation.toLowerCase(),join(a.env.NPM_CONFIG_PREFIX,'node_modules',pkg).toLowerCase());
      await a.click('#btn-backup');
      await a.until("ui.view==='preview'&&!ui.busy",80000);
      assert.ok(await a.js('ui.preview.result.backupOnly&&ui.preview.result.items.every(i=>!i.selectable)'));
    };
    const refuse=async(label,pattern,actual=backups)=>{
      await gate();
      await a.click('#commit');
      await a.until("ui.view==='done'&&!ui.busy",45000);
      const error=await a.js("$('#finish-detail').innerText");
      assert.match(error,/原文件已保留/);
      assert.match(error,pattern);
      await unchanged();
      const entries=await readdir(actual).catch(e=>{if(e.code==='ENOENT')return [];throw e});
      assert.deepEqual(entries,[]);
      await shot(a,label);
      record(label,{detail:error.slice(0,210),preserved:true,outputCount:entries.length});
    };
    return {a,home,root,backups,unchanged,preview,refuse};
  }
  await runCase('storage-capacity',async()=>{
    const {home,root,preview,refuse}=await prepare();
    const space=await guest('storage-sparse','-Target',home);
    assert.ok(space.sparse&&space.logical>space.available);
    record('sparse-input',space);
    await preview();
    await refuse('insufficient-space',/驱动器空间不足/);
    assert.equal((await stat(join(root,'sessions','insufficient.jsonl'))).size,space.logical);
  });
  await runCase('storage-permissions',async()=>{
    const {home,preview,refuse}=await prepare();
    await guest('storage-deny','-Target',home);
    await preview();
    await refuse('write-denied',/拒绝访问|访问被拒绝|os error 5\b/);
  });
  await runCase('storage-drive',async()=>{
    const {a,home,preview,refuse}=await prepare();
    assert.equal((await guest('storage-map','-Target',home)).connected,true);
    await a.click('#btn-settings');
    const location='Q:\\备份';
    await a.js("$('#backup-dir').value="+JSON.stringify(location));
    await a.click('#settings-save');
    await a.until("!ui.busy&&!$('#dialog').open");
    assert.equal(await a.js('ui.config.backupDir'),location);
    await preview();
    assert.equal(await a.js('ui.preview.result.backupDir'),location);
    assert.equal((await guest('storage-unmap','-Target',home)).connected,false);
    const volume=join(home,'Documents','external');
    await refuse('drive-unavailable',/可用的本地驱动器|驱动器不可用|找不到指定的路径|os error 3\b/,join(volume,'备份'));
    assert.deepEqual(await readdir(volume),['aic-test-id.txt']);
  });
  await runCase('storage-config',async()=>{
    const {a,preview,refuse}=await prepare();
    await preview();
    const settings=join(a.env.LOCALAPPDATA,'AICleaner','config.json');
    await write(settings,'{"broken":');
    await refuse('invalid-settings',/设置文件无法解析/);
    assert.equal(await readFile(settings,'utf8'),'{"broken":');
  });
  await runCase('storage-large',async()=>{
    const {a,root,backups,preview,unchanged}=await prepare();
    const length=128*1024*1024;
    const deep='sessions/'+('会话测试目录-1234567890/'.repeat(12))+'大文件.jsonl';
    const path=join(root,deep);
    assert.ok(path.length>260);
    await write(path,randomBytes(length));
    const source=await hashFile(path);
    await preview();
    await gate();
    await a.click('#commit');
    await a.until("ui.view==='done'&&!ui.busy",180000);
    const detail=await a.js("$('#finish-detail').innerText");
    assert.match(detail,/已备份 3 个文件/);
    await shot(a,'large-backup');
    const files=await readdir(backups);
    assert.equal(files.length,1);
    assert.match(files[0],/\.zip$/i);
    const archive=join(backups,files[0]);
    const rows=await guest('inspect-zip','-Target',archive);
    const large=rows.find(row=>row.entry==='data/'+deep);
    assert.ok(large&&large.bytes===length&&large.hash===source);
    const archiveHash=await hashFile(archive);
    await a.click('#done-history');
    await a.until("!!$('#backup-0')&&!ui.busy");
    await a.click('#verify');
    await a.until("!ui.busy&&$('#verified').textContent.includes('校验通过')",180000);
    await a.click('#recover');
    await a.click('#restore-confirm');
    await a.until("!ui.busy&&!!$('#open-restored')",180000);
    const out=await a.js("$('#dialog dd').textContent");
    assert.equal(dirname(out),backups);
    assert.ok(join(out,deep).length>260);
    assert.equal(await hashFile(join(out,deep)),source);
    assert.equal(await hashFile(path),source);
    assert.equal(await readFile(join(out,'config.toml'),'utf8'),config);
    assert.equal(await readFile(join(out,'sessions','标记.jsonl'),'utf8'),conversation);
    assert.equal(await hashFile(archive),archiveHash);
    assert.equal((await readdir(backups)).length,2);
    await unchanged();
    await shot(a,'large-restored');
    record('large-roundtrip',{bytes:length,zipBytes:(await stat(archive)).size,archiveHash,source,
      sourceChars:path.length,copyChars:join(out,deep).length,files:3,verified:true,restored:true});
  });
}
