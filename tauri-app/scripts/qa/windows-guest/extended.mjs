// Imported only after verify.mjs and the read-only disc have checked this
// disposable, disconnected Windows guest. Neither case invokes an uninstaller.
import assert from 'node:assert/strict';
import {join,dirname,parse} from 'node:path';
import {userInfo,hostname} from 'node:os';
import {copyFile,readFile,readdir,mkdir,open,statfs,lstat} from 'node:fs/promises';
import {createHash,randomBytes} from 'node:crypto';
import {setTimeout as pause} from 'node:timers/promises';

const MiB=1024*1024;
const digest=bytes=>createHash('sha256').update(bytes).digest('hex');

export async function exerciseExtended({run,runCase,appFor,guest,write,record,shot,ready,gate}){
  assert.match(run,/^[a-f0-9]{12}$/);
  assert.equal(hostname().toLowerCase(),'aic-qa-'+run.slice(0,8));
  assert.equal(userInfo().username,'验收用户');
  await gate();
  const setup=async vars=>{
    // Shell file dialogs resolve the standard folders using this isolated
    // process profile. Never let the picker fall back to the real desktop.
    for(const name of ['Desktop','Documents','Downloads']){
      await mkdir(join(vars.USERPROFILE,name),{recursive:true});
    }
    await write(join(vars.NPM_CONFIG_PREFIX,'node_modules','@openai','codex','package.json'),
      JSON.stringify({name:'@openai/codex',version:'0.172.0'}));
    await write(join(vars.USERPROFILE,'.codex','config.toml'),'qa = true');
    await write(join(vars.USERPROFILE,'.codex','sessions','样本.jsonl'),'{"qa":1}');
  };
  async function preview(a) {
    await ready(a);
    await a.click('[data-tab=backup]');
    const row=await a.js("ui.visible.findIndex(p=>p.kind==='npm'&&p.name==='@openai/codex')");
    assert.ok(row>=0);
    await a.click('#sw-'+row);
    const spec=await a.js('selectedApp()');
    assert.equal(spec.installLocation.toLowerCase(),join(a.env.NPM_CONFIG_PREFIX,'node_modules','@openai','codex').toLowerCase());
    await a.click('#btn-backup');
    await a.until("ui.view==='preview'&&!ui.busy",70000);
    assert.ok(await a.js("ui.preview.result.backupOnly&&ui.preview.result.items.every(x=>!x.selectable)"));
  }

  await runCase('extra-restore',async()=>{
    const a=await appFor(setup);
    const home=a.env.USERPROFILE;
    const dir=join(home,'Documents','AI Cleaner Backups');
    const old=join(home,'旧的备份'),dest=join(home,'新的副本');
    await mkdir(old);
    await mkdir(dest);
    await write(join(dest,'config.toml'),'existing destination file');
    await preview(a);
    await a.click('#commit');
    await a.until("ui.view==='done'&&!ui.busy",60000);
    const saved=await readdir(dir);
    assert.equal(saved.length,1);
    const zip=saved[0];
    assert.ok(zip.endsWith('.zip'));
    await copyFile(join(dir,zip),join(old,zip));
    await write(join(home,'.codex','config.toml'),'new live config');
    await a.click('#done-history');
    await a.until("!ui.busy&&!!$('#backup-0')");
    async function pick(mode,control){
      const response=guest(mode,'-Target',home,'-AppProcess',String(a.instance.pid))
        .then(value=>({value}),error=>({error}));
      await a.click(control);
      const result=await response;
      if(result.error)throw result.error;
      assert.equal(result.value.cancelled,mode==='pick-cancel');
      assert.equal(result.value.owner,a.instance.pid);
      record('native-picker',{mode,cancelled:result.value.cancelled});
    }
    await pick('pick-history','#history-choose');
    await a.until("!ui.busy&&!!$('#history-default')&&!!$('#backup-0')");
    assert.equal(await a.js("$('.history-head .path').title"),old);
    assert.equal(await a.js("ui.config.backupDir"),dir);
    await a.click('#verify');
    await a.until("!ui.busy&&$('#verified').textContent.includes('校验通过')",40000);
    await shot(a,'external-backups');
    await a.click('#recover');
    await pick('pick-cancel','#restore-choose');
    assert.equal(await a.js("$('#restore-path').textContent"),old);
    assert.deepEqual(await readdir(old),[zip]);
    await pick('pick-restore','#restore-choose');
    await a.until("$('#restore-path').textContent.includes('新的副本')");
    assert.equal(await a.js("$('#restore-path').textContent"),dest);
    await shot(a,'restore-elsewhere');
    await a.click('#restore-confirm');
    await a.until("!ui.busy&&!!$('#open-restored')",50000);
    const restored=await a.js("$('#dialog dd').textContent");
    assert.equal(dirname(restored),dest);
    assert.equal(await readFile(join(restored,'config.toml'),'utf8'),'qa = true');
    assert.equal(await readFile(join(restored,'sessions','样本.jsonl'),'utf8'),'{"qa":1}');
    assert.equal(await readFile(join(dest,'config.toml'),'utf8'),'existing destination file');
    assert.equal(await readFile(join(home,'.codex','config.toml'),'utf8'),'new live config');
    assert.deepEqual(await readFile(join(old,zip)),await readFile(join(dir,zip)));
    await shot(a,'restore-elsewhere-done');
    await a.click('#restore-back');
    await a.until("!ui.busy&&!!$('#history-default')");
    await a.click('#history-default');
    await a.until("!ui.busy&&!!$('#backup-0')&&!$('#history-default')");
    assert.equal(await a.js("$('.history-head .path').title"),dir);
    assert.equal(await a.js("(async()=> (await invoke('get_config')).backupDir)()"),dir);
    record('other-folder-restored',{files:2,archivesMatch:true,preferencesPreserved:true,sourcePreserved:true,destinationPreserved:true});
  });

  await runCase('extra-disk-full',async()=>{
    // A dedicated 256 MiB NTFS partition on the guest's single virtual disk.
    // Never write the pressure file to C: or to a user-selected volume.
    const a=await appFor(setup);
    const proof=await guest('scratch-disk');
    assert.equal(proof.run,run);
    assert.match(proof.path,new RegExp('^[D-Z]:\\\\AIC-'+run+'$','i'));
    assert.ok(proof.size>220*MiB&&proof.size<257*MiB&&proof.free>=170*MiB);
    assert.equal((await lstat(proof.path)).isSymbolicLink(),false);
    assert.equal((await readFile(join(parse(proof.path).root,'fixture-id.txt'),'utf8')).trim(),run);
    const initial=await statfs(proof.path);
    assert.ok(initial.blocks*initial.bsize<257*MiB&&initial.blocks*initial.bsize>220*MiB);
    const dir=join(proof.path,'Backups');
    const live=join(a.env.USERPROFILE,'.codex','sessions','演示.jsonl');
    const bytes=randomBytes(112*MiB);
    const checksum=digest(bytes);
    await write(live,bytes);
    await a.click('#btn-settings');
    await a.js("$('#backup-dir').value="+JSON.stringify(dir));
    await a.click('#settings-save');
    await ready(a);
    assert.equal(await a.js("ui.config.backupDir"),dir);
    await preview(a);
    await gate();
    const chunk=Buffer.alloc(MiB,0x55);
    const reserve=await open(join(proof.path,'pressure.bin'),'wx');
    let startedAt,pressure=0;
    try {
      await a.click('#commit');
      await a.until("ui.busy&&ui.transfer?.phase==='backup'&&ui.transfer.done>0&&ui.transfer.done<ui.transfer.total",80000);
      startedAt=await a.js('ui.transfer.done');
      assert.ok(startedAt>0&&startedAt<bytes.length);
      record('pressure-start',{progressBytes:startedAt,freeBefore:proof.free});
      for(let n=0;n<257;n++){
        const disk=await statfs(proof.path);
        if(disk.bsize*disk.bavail<MiB)break;
        try {await reserve.writeFile(chunk);pressure+=MiB;}
        catch(e){if(e.code==='ENOSPC')break;throw e}
      }
      await reserve.sync();
    } finally {await reserve.close();}
    await a.until("!ui.busy&&ui.view==='done'",150000);
    const report=await a.js("$('#finish-detail').innerText");
    assert.match(report,/原文件已保留/);
    assert.match(report,/空间|磁盘已满|os error (112|39)\b/);
    assert.ok(pressure>0);
    assert.equal(digest(await readFile(live)),checksum);
    assert.equal(await readFile(join(a.env.USERPROFILE,'.codex','config.toml'),'utf8'),'qa = true');
    assert.deepEqual(await readdir(dir),[]);
    await shot(a,'full-during-backup');
    record('pressure-stopped-backup',{startedAt,pressure,preserved:true,hashMatched:true,outputCount:0,bytes:bytes.length,message:report.slice(0,180)});
  });
}
