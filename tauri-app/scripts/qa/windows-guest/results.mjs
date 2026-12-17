// Host-side reader. The guest cannot choose an output path or run any host action.
import {readFile,mkdir,writeFile,stat} from 'node:fs/promises';
import {join,resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';

export function parseLabLog(raw) {
  assert.ok(raw.length<=48*1024*1024,'Unexpected serial stream size.');
  const packets=[],blocks=[];
  let invalid=0,offset=0,meta;
  for(const line of raw.toString('ascii').split(/\r?\n/)){
    const control=line.match(/^AIC\|([A-Za-z0-9+/=]+)$/);
    const binary=line.match(/^DATA\|([0-9]{1,9})\|([A-Za-z0-9+/=]+)$/);
    if(control){
      let value;
      try {value=JSON.parse(Buffer.from(control[1],'base64').toString('utf8'))}
      catch {invalid++;continue}
      if(!value||typeof value.event!=='string'||!/^[a-z0-9-]{1,56}$/.test(value.event)||!Number.isFinite(Date.parse(value.utc))) {invalid++;continue}
      packets.push(value);
      if(value.event==='file-begin'){
        assert.ok(!meta,'More than one test run in this log.');
        meta=value.detail;
        assert.ok(meta&&Number.isInteger(meta.size)&&meta.size>0&&meta.size<=16*1024*1024&&/^[a-f0-9]{64}$/i.test(meta.sha256));
      }
    } else if(binary) {
      if(!meta||Number(binary[1])!==offset){invalid++;continue}
      const block=Buffer.from(binary[2],'base64');
      if(block.length>12288||block.length+offset>meta.size){invalid++;continue}
      blocks.push(block);offset+=block.length;
    } else if(line.trim())invalid++;
  }
  const bytes=Buffer.concat(blocks);
  const verified=!!meta&&offset===meta.size&&createHash('sha256').update(bytes).digest('hex')===meta.sha256.toLowerCase();
  return {packets,bytes,verified,invalid};
}


const digest=bytes=>createHash('sha256').update(bytes).digest('hex');
async function releaseMatches(env,exe) {
  if(!/^\d+\.\d+\.\d+$/.test(env.appVersion))return false;
  const root=fileURLToPath(new URL('../../../dist/',import.meta.url));
  const folder=join(root,'AI-Cleaner-tauri-'+env.appVersion+'-windows-x64');
  try {
    return digest(await readFile(folder+'.zip'))===String(env.sha256).toLowerCase()&&
      digest(await readFile(join(folder,'AI-Cleaner.exe')))===String(exe?.hash).toLowerCase();
  } catch {return false}
}

export function assessLab({packets,verified,invalid},artifactMatches) {
  const matches=label=>packets.filter(p=>p.event===label);
  const first=label=>matches(label)[0]?.detail;
  const env=first('machine')||{};
  const valid=artifactMatches&&invalid===0&&matches('machine').length===1&&matches('failed').length===0&&
    matches('failure').length===0&&matches('extracted').length===1&&
    packets.at(-1)?.event==='finished'&&matches('finished').length===1&&env.vm==='VMware'&&env.admin===false&&
    env.ipAdapters===0&&env.account==='验收用户'&&matches('first').length===1&&matches('second').length===1;
  const display=['first','second'].every(key=>{
    const p=first(key);
    return p?.visibleWithRuntime&&(env.appVersion!=='0.5.0'||p.title==='AI Cleaner · 卸载 AI 工具')&&p.runtimeChildren>0&&matches(key+'-closed').length===1&&first(key+'-closed')?.exit===0&&p.frame?.Fits===true&&p.frame.Width===env.width&&p.frame.Height===env.height&&
      p.dpi===p.requestedDpi&&p.dpi===96*env.scale/100;
  });
  const failure=first('unavailable');
  const missing=first('missing-channel');
  const runtime=!!(matches('runtime-test-failed').length===0&&failure?.forcedEmptyRuntime&&missing?.betaOnly&&
    /指定的.*WebView2/.test(failure.message)&&/未检测到.*WebView2/.test(missing.message)&&
    ['unavailable','missing-channel'].every(label=>{
      const item=first(label);
      return matches(label).length===1&&matches(label+'-closed').length===1&&item?.class==='#32770'&&item.runtimeChildren===0&&
        item.frame?.Fits===true&&/安装|运行时/.test(item.message)&&first(label+'-closed')?.exit===1;
    }));
  const startup=display&&runtime&&verified&&first('extracted')?.version===env.appVersion&&env.webview2?.length>0;
  const cases=['exe','exe-upgrade','exe-delayed','msi','msix','npm-failure','npm','non-targets'];
  const exactGroup=(label,field,expected,check)=>{
    const records=matches(label).map(p=>p.detail);
    return records.length===expected.length&&expected.every(x=>records.some(row=>row?.[field]===x&&check(row)));
  };
  const cleanup=first('cleanup-independent');
  const backups=exactGroup('restore-independent','label',['backup','cleanup'],r=>r.files===4&&r.excluded===true)&&
    matches('zip-external-hashes').length>=2&&matches('zip-external-hashes').every(p=>p.detail?.matched===4&&p.detail.excluded===3)&&
    first('restore-did-not-overwrite')?.updatedConfigRetained===true&&first('corrupt-zip-blocked')?.recoverDisabled===true&&
    /原文件已保留/.test(first('lock-stopped-cleanup')?.detail)&&cleanup?.selected===3&&cleanup.removedFiles===3&&
    cleanup.backedUp===4&&cleanup.recovered===4&&cleanup.retained===4&&cleanup.bytes>0&&cleanup.firstArchivePreserved===true;
  const controls=exactGroup('visible-controls','label',['software','cleanup-confirm','cleanup-done'],
    row=>row.scale===env.scale/100&&row.clipped?.length===0);
  const functional=env.mode==='full'&&exactGroup('pass','name',cases,()=>true)&&first('summary')?.passed===cases.length&&
    matches('failure').length===0&&first('node-exited')===0&&first('summary')?.failed===0&&first('finished')?.code===0&&
    first('other-registrations')?.before>0&&first('other-registrations')?.removed===0&&
    exactGroup('exe-independent','tag',['primary','old','delayed'],s=>s.registered===false&&s.file===false&&s.marker===false)&&
    first('msi-independent')?.productState===-1&&first('msix-independent')?.registered===false&&
    first('npm-independent')?.neighbourRetained&&first('shared-install-protected')?.retained&&first('npm-error-retained')?.config&&
    matches('confirmation-cancelled').length===4&&matches('confirmation-cancelled').every(x=>x.detail?.retained===true)&&
    matches('readonly').length===5&&matches('readonly').every(x=>x.detail?.preserved===true)&&backups;
  const msi=verified&&matches('pass').some(p=>p.detail.name==='msi')&&first('msi-independent')?.productState===-1&&
    matches('msi-os-dialog').length===3&&first('other-registrations')?.removed===0;
  const check=first('portable-smoke');
  const portable=!!(env.mode==='portable'&&matches('portable-smoke').length===1&&check?.passed===true&&check.code===0&&
    /^[a-f0-9]{64}$/i.test(check.scriptSha256)&&check.output?.includes('PASS Claude Code restore: 3 files, live settings preserved')&&
    check.output.includes('PASS Windows portable smoke test')&&first('finished')?.code===0);
  const storageCases=['storage-capacity','storage-permissions','storage-drive','storage-config','storage-large','non-targets'];
  const input=first('sparse-input'),copy=first('large-roundtrip');
  const storage=!!(env.mode==='storage'&&exactGroup('pass','name',storageCases,()=>true)&&
    first('summary')?.passed===storageCases.length&&first('summary')?.failed===0&&first('node-exited')===0&&
    first('finished')?.code===0&&first('other-registrations')?.removed===0&&first('other-registrations')?.before>0&&
    input?.sparse===true&&input.logical>input.available&&copy?.bytes===128*1024*1024&&copy.zipBytes>=120*1024*1024&&
    copy.sourceChars>260&&copy.copyChars>260&&copy.verified===true&&copy.restored===true&&copy.files===3&&
    ['insufficient-space','write-denied','drive-unavailable','invalid-settings'].every(key=>
      matches(key).length===1&&first(key)?.preserved===true&&first(key)?.outputCount===0));
  const block=(names)=>exactGroup('pass','name',names,()=>true)&&first('summary')?.passed===names.length&&
    first('summary')?.failed===0&&first('node-exited')===0&&first('finished')?.code===0&&
    first('other-registrations')?.removed===0&&first('other-registrations')?.before>0;
  const installed=first('msi-installed'),uninstalled=first('msi-independent'),scope=first('machine-msi-scope');
  const retained=first('machine-msi-cancel-retained');
  const machineMsi=!!(env.mode==='machine'&&block(['msi','non-targets'])&&
    scope?.allUsers&&scope.standardUser&&scope.hklm&&retained?.file&&retained.registered&&retained.marker&&
    first('machine-msi-install')?.run===env.run&&first('machine-msi-install')?.product===installed?.guid&&
    installed?.registered&&installed.productState===5&&installed.matches&&installed.file&&installed.marker&&
    String(installed.details?.AssignmentType)==='1'&&uninstalled?.guid===installed.guid&&uninstalled.productState===-1&&
    !uninstalled.arp&&!uninstalled.registered&&!uninstalled.file&&!uninstalled.marker&&
    matches('msi-os-dialog').length>=2&&first('confirmation-cancelled')?.retained===true&&
    first('readonly')?.preserved===true);
  const recovered=first('other-folder-restored'),pressure=first('pressure-stopped-backup');
  const extended=!!(env.mode==='extended'&&block(['extra-restore','extra-disk-full','non-targets'])&&
    exactGroup('native-picker','mode',['pick-history','pick-cancel','pick-restore'],r=>r.cancelled===(r.mode==='pick-cancel'))&&
    recovered?.files===2&&recovered.archivesMatch&&recovered.preferencesPreserved&&recovered.sourcePreserved&&recovered.destinationPreserved&&
    first('pressure-start')?.progressBytes===pressure?.startedAt&&pressure?.startedAt>0&&pressure.startedAt<pressure.bytes&&
    pressure.bytes===112*1024*1024&&pressure.pressure>0&&pressure.preserved&&pressure.hashMatched&&pressure.outputCount===0&&
    /原文件已保留/.test(pressure.message));
  const busy=first('msix-in-use'),lock=first('msix-lock-released'),pkg=first('msix-installed');
  // A successful removal despite the lock is not an OS error test.
  const msixRejected=!!(env.mode==='msix-lock'&&busy?.registered===true&&busy.reportedRemoved===false&&
    /Windows 未能确认 MSIX 卸载完成/.test(busy.message));
  const msixInUse=!!(env.mode==='msix-lock'&&block(['msix','non-targets'])&&matches('msix-in-use').length===1&&
    lock?.held&&lock.released&&pkg?.registered&&pkg.matches&&typeof pkg.fullName==='string'&&
    pkg.fullName===lock.package&&busy?.retained&&first('readonly')?.preserved===true&&
    first('msix-independent')?.registered===false&&first('confirmation-cancelled')?.retained===true&&
    ((busy.reportedRemoved===true&&busy.registered===false&&busy.message==='')||
      (busy.reportedRemoved===false&&busy.registered===true&&
       (msixRejected||/Windows 仍登记着这个应用/.test(busy.message)))));
  const keyboard=!!(env.mode==='keyboard'&&block(['keyboard','non-targets'])&&
    first('keyboard-ready')?.run===env.run&&first('keyboard-ready')?.sample==='@openai/codex'&&
    first('keyboard-picked')?.sample==='@openai/codex'&&first('keyboard-picked')?.exact&&first('keyboard-picked')?.focused&&
    first('keyboard-refreshed')?.query&&first('keyboard-refreshed')?.selected&&first('keyboard-refreshed')?.token&&
    first('keyboard-complete')?.cleared&&first('keyboard-complete')?.focus==='search'&&
    JSON.stringify(first('keyboard-complete')?.keys)==='["Ctrl+F","ArrowDown","F5","Escape"]');
  const rejectedConsent=first('machine-consent-declined');
  const machineUacDeclined=!!(machineMsi&&matches('machine-consent-declined').length===1&&
    rejectedConsent?.registered===true&&rejectedConsent.file===true&&rejectedConsent.marker===true&&
    matches('msi-os-dialog').length>=3);
  // 0.5.0 records the permission state independently from the names in the
  // list. A missing, partial or unbound result cannot count as an MSIX pass.
  const policies=matches('inventory-policy').map(p=>p.detail);
  const permissions=matches('msix-permission').map(p=>p.detail);
  const checkedPolicies=policies.length>0&&policies.length===matches('ui-ready').length&&policies.every(p=>
    Array.isArray(p?.partial)&&!p.partial.length&&Number.isInteger(p.count)&&p.count>=0&&
    Number.isInteger(p.removable)&&p.removable>=0&&p.removable<=p.count);
  const checkedMsix=checkedPolicies&&permissions.length>=2&&permissions.every(p=>
    p?.expectedFamily===true&&p.bound===true&&p.allowed===true)&&permissions.some(p=>p.version==='1.0.0.0')&&
    (env.mode!=='full'||permissions.some(p=>p.version==='1.0.1.0'));
  const mustCheck=env.appVersion==='0.5.0'&&['full','msix-lock'].includes(env.mode);
  const modes={
    keyboard,
    'msix-lock':msixInUse,
    machine:machineMsi,extended,
    startup:first('finished')==='startup',
    portable,storage,
    msi:msi&&first('finished')?.code===0,
    full:msi&&functional&&first('backup-directory-opened')?.opened&&first('no-remove-respected')?.retained&&
      first('no-remove-respected')?.invoked===false&&controls
  };
  const complete=!!(valid&&startup&&(!mustCheck||checkedMsix)&&Object.hasOwn(modes,env.mode)&&modes[env.mode]);
  return {version:env.appVersion,mode:env.mode,complete,artifactMatches,display:!!display,runtime,msi:!!msi,
    functional:!!functional,portable,storage,machineMsi,machineUacDeclined,checkedMsix,extended,keyboard,msixInUse,msixRejected:msixInUse&&msixRejected,verified,passed:matches('pass').map(p=>p.detail?.name),failed:matches('failure').map(p=>p.detail?.name)};
}

if(process.argv[1]&&resolve(process.argv[1])===resolve(fileURLToPath(import.meta.url))){
  const args=process.argv.slice(2);
  const checkOnly=args[0]==='--check';
  const [log,dest]=checkOnly?args.slice(1):args;
  assert.ok(log&&args.length<=2,'Specify the VMware serial log and optionally a fresh output directory.');
  assert.ok((await stat(log)).size<=48*1024*1024);
  const {packets,bytes,verified,invalid}=parseLabLog(await readFile(log));
  const matches=label=>packets.filter(p=>p.event===label);
  const first=label=>matches(label)[0]?.detail;
  if(!dest&&!checkOnly){
    for(const p of packets.slice(-7))console.log(p.utc,p.event,JSON.stringify(p.detail).slice(0,520));
    console.log('events',packets.length,'data',bytes.length,'verified',verified,'malformed',invalid);
  }else{
    assert.equal(invalid,0,'Incomplete or corrupt virtual serial log.');
    assert.equal(matches('machine').length,1);
    assert.equal(packets.at(-1)?.event,'finished','Guest has not finished.');
    const env=first('machine');
    assert.ok(env.vm==='VMware'&&env.admin===false&&env.ipAdapters===0&&env.account==='验收用户');
    assert.ok(matches('first').length===1&&matches('second').length===1&&first('first').visibleWithRuntime&&first('second').visibleWithRuntime);
    if(env.mode==='full'||first('file-begin'))assert.ok(verified,'Evidence ZIP integrity check failed.');
    if(!checkOnly){
      const folder=resolve(dest);
      await mkdir(folder,{recursive:false});
      await writeFile(join(folder,'guest-log.json'),JSON.stringify(packets,null,2),{flag:'wx'});
      if(verified)await writeFile(join(folder,'screens.zip'),bytes,{flag:'wx'});
    }
    const result=assessLab({packets,verified,invalid},await releaseMatches(env,first('extracted')));
    console.log(JSON.stringify(result));
    if(!result.complete)process.exitCode=1;
  }
}
