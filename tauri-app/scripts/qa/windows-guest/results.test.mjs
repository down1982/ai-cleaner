// Parser and verdict tests only. These never launch the product or a virtual machine.
import test from 'node:test';
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {assessLab,parseLabLog} from './results.mjs';

const event=(event,detail)=>({event,detail,utc:'2026-12-12T00:00:00Z'});
const encode=v=>Buffer.from(v).toString('base64');
const packet=(name,details)=>'AIC|'+encode(JSON.stringify(event(name,details)))+'\n';
const data='sample bytes';
const header=packet('file-begin',{size:data.length,sha256:createHash('sha256').update(data).digest('hex')});
const block='DATA|0|'+encode(data)+'\n';

test('transport validates offset, length, SHA-256 and malformed event records',()=>{
  const sample=parseLabLog(Buffer.from(header+block));
  assert.equal(sample.verified,true);
  assert.equal(sample.invalid,0);
  assert.equal(sample.bytes.toString(),data);
  for(const bad of ['DATA|0|'+encode('tamper bytes'),'DATA|1|'+encode(data),'DATA|0|'+encode('half')]){
    assert.equal(parseLabLog(Buffer.from(header+bad)).verified,false);
  }
  assert.equal(parseLabLog(Buffer.from(header+block+block)).invalid,1);
  assert.equal(parseLabLog(Buffer.from('AIC|YWJj\n')).invalid,1);
  assert.throws(()=>parseLabLog(Buffer.from(header+header)));
});

function startup(){
  const env={mode:'startup',vm:'VMware',admin:false,ipAdapters:0,account:'验收用户',appVersion:'0.0.0',webview2:['1'],width:1024,height:768,scale:100};
  const frame={Width:1024,Height:768,Fits:true};
  const normal={visibleWithRuntime:true,runtimeChildren:1,frame,dpi:96,requestedDpi:96};
  const dialog={class:'#32770',frame,runtimeChildren:0};
  return {verified:true,invalid:0,packets:[
    event('machine',env),event('extracted',{version:'0.0.0'}),
    event('first',normal),event('first-closed',{exit:0}),
    event('second',normal),event('second-closed',{exit:0}),
    event('unavailable',{...dialog,forcedEmptyRuntime:true,message:'指定的 WebView2 运行时不可用'}),
    event('unavailable-closed',{exit:1}),
    event('missing-channel',{...dialog,betaOnly:true,message:'未检测到 WebView2 运行时'}),
    event('missing-channel-closed',{exit:1}),event('finished','startup')
  ]};
}

test('startup success is specific to one isolated guest and exact build',()=>{
  assert.equal(assessLab(startup(),true).complete,true);
  assert.equal(assessLab(startup(),false).complete,false);
  for(const change of [{admin:true},{ipAdapters:1},{account:'other'},{mode:'full'},{mode:'msi'},{mode:'storage'},{mode:'__proto__'},{appVersion:'1.2.3'},{scale:125}]){
    const log=startup();
    Object.assign(log.packets[0].detail,change);
    assert.equal(assessLab(log,true).complete,false);
  }
});

test('clipping, runtime fallback errors, missing evidence and failed cases cannot pass',()=>{
  for(const change of [
    log=>{log.packets[2].detail.frame.Fits=false},
    log=>{log.packets[2].detail.dpi=144},
    log=>{log.packets[3].detail.exit=1},
    log=>{log.packets[6].detail.message='Error'},
    log=>{log.packets[8].detail.class='Tauri Window'},
    log=>{log.packets[8].detail.runtimeChildren=1},
    log=>{log.packets.pop()},
    log=>{log.invalid++},
    log=>{log.verified=false},
    log=>{log.packets.splice(3,0,event('runtime-test-failed','bad'))},
    log=>{log.packets.splice(3,0,event('failure',{name:'bad'}))},
    log=>{log.packets.splice(3,0,event('first-closed',{exit:0}))},
    log=>{log.packets.splice(6,0,event('unavailable-closed',{exit:1}))},
    log=>{log.packets.splice(3,0,event('failed','bad'))}
  ]) {
    const log=startup();
    change(log);
    assert.equal(assessLab(log,true).complete,false);
  }
});

test('portable pass requires restore evidence, successful process and final result',()=>{
  const fresh=()=>{
    const log=startup();
    log.packets[0].detail.mode='portable';
    log.packets.pop();
    log.packets.push(event('portable-smoke',{
      output:'PASS Claude Code restore: 3 files, live settings preserved\nPASS Windows portable smoke test',
      passed:true,code:0,scriptSha256:'A'.repeat(64)
    }),event('finished',{code:0}));
    return log;
  };
  assert.equal(assessLab(fresh(),true).complete,true);
  for(const change of [{code:1},{passed:false},{scriptSha256:null},{output:'PASS Windows portable smoke test'},{output:''}]){
    const log=fresh();
    Object.assign(log.packets.at(-2).detail,change);
    assert.equal(assessLab(log,true).complete,false);
  }
  const log=fresh();
  log.packets.at(-1).detail.code=1;
  assert.equal(assessLab(log,true).complete,false);
});

function cases(mode,names) {
  const log=startup();
  log.packets[0].detail.mode=mode;
  log.packets.pop();
  log.packets.push(...names.map(name=>event('pass',{name})),
    event('other-registrations',{before:100,removed:0}),
    event('summary',{passed:names.length,failed:0}),
    event('node-exited',0),event('finished',{code:0}));
  return log;
}

test('storage verdict requires both preservation and a verified long-path copy',()=>{
  function sample(){
    const log=cases('storage',['storage-capacity','storage-permissions','storage-drive','storage-config','storage-large','non-targets']);
    log.packets.splice(-4,0,
      event('sparse-input',{sparse:true,available:1000,logical:2000}),
      ...['insufficient-space','write-denied','drive-unavailable','invalid-settings'].map(label=>
        event(label,{preserved:true,outputCount:0})),
      event('large-roundtrip',{bytes:128*1024*1024,zipBytes:128*1024*1024,sourceChars:340,copyChars:380,verified:true,restored:true,files:3}));
    return log;
  }
  assert.equal(assessLab(sample(),true).complete,true);
  for(const [key,value] of [
    ['sparse-input',{logical:900}],['write-denied',{outputCount:1}],['invalid-settings',{preserved:false}],
    ['large-roundtrip',{copyChars:120}],['large-roundtrip',{restored:false}],['large-roundtrip',{zipBytes:256}],
    ['other-registrations',{removed:1}]
  ]){
    const log=sample();
    Object.assign(log.packets.find(p=>p.event===key).detail,value);
    assert.equal(assessLab(log,true).complete,false);
  }
});

test('machine MSI must be verified as all-users and cancel must preserve the sample',()=>{
  const fixture=()=>{
    const log=cases('machine',['msi','non-targets']);
    log.packets[0].detail.run='abcde1234567';
    log.packets.splice(-4,0,
      event('machine-msi-install',{product:'fixture',run:'abcde1234567'}),
      event('msi-installed',{guid:'fixture',registered:true,productState:5,matches:true,file:true,marker:true,details:{AssignmentType:'1'}}),
      event('machine-msi-scope',{allUsers:true,standardUser:true,hklm:true}),
      event('machine-msi-cancel-retained',{file:true,registered:true,marker:true}),
      event('msi-independent',{guid:'fixture',productState:-1,arp:false,file:false,registered:false,marker:false}),
      event('msi-os-dialog',{}),event('msi-os-dialog',{}),
      event('confirmation-cancelled',{retained:true}),event('readonly',{preserved:true}));
    return log;
  };
  assert.ok(assessLab(fixture(),true).complete);
  assert.equal(assessLab(fixture(),true).machineUacDeclined,false);
  const rejected=fixture();
  rejected.packets.splice(-4,0,event('msi-os-dialog',{}),event('machine-consent-declined',{file:true,registered:true,marker:true}));
  assert.equal(assessLab(rejected,true).machineUacDeclined,true);
  rejected.packets.find(p=>p.event==='machine-consent-declined').detail.marker=false;
  assert.equal(assessLab(rejected,true).machineUacDeclined,false);
  for(const [key,update] of [['msi-installed',{details:{AssignmentType:'0'}}],['msi-independent',{file:true}],
    ['machine-msi-cancel-retained',{registered:false}],['machine-msi-install',{product:'other'}],['other-registrations',{removed:1}]]){
    const log=fixture();
    Object.assign(log.packets.find(p=>p.event===key).detail,update);
    assert.equal(assessLab(log,true).complete,false);
  }
});

test('native restore and mid-write exhaustion require independent evidence',()=>{
  const fixture=()=>{
    const log=cases('extended',['extra-restore','extra-disk-full','non-targets']);
    log.packets.splice(-4,0,
      ...['pick-history','pick-cancel','pick-restore'].map(mode=>event('native-picker',{mode,cancelled:mode==='pick-cancel'})),
      event('other-folder-restored',{files:2,archivesMatch:true,preferencesPreserved:true,sourcePreserved:true,destinationPreserved:true}),
      event('pressure-start',{progressBytes:1200}),
      event('pressure-stopped-backup',{startedAt:1200,bytes:112*1024*1024,pressure:123,preserved:true,hashMatched:true,outputCount:0,message:'原文件已保留'}));
    return log;
  };
  assert.ok(assessLab(fixture(),true).complete);
  for(const [key,update] of [['native-picker',{cancelled:true}],['other-folder-restored',{preferencesPreserved:false}],
    ['pressure-stopped-backup',{outputCount:1}],['pressure-stopped-backup',{hashMatched:false}],['pressure-start',{progressBytes:0}]]){
    const log=fixture();
    Object.assign(log.packets.find(p=>p.event===key).detail,update);
    assert.equal(assessLab(log,true).complete,false);
  }
});

test('MSIX in use distinguishes actual rejection from delayed or successful removal',()=>{
  for(const rejected of [true,false]){
    const log=cases('msix-lock',['msix','non-targets']);
    log.packets.splice(-4,0,
      event('msix-installed',{registered:true,matches:true,fullName:'sample'}),
      event('confirmation-cancelled',{retained:true}),
      event('msix-lock-released',{held:true,released:true,package:'sample'}),
      event('msix-in-use',{reportedRemoved:!rejected,registered:rejected,retained:true,
        message:rejected?'Windows 未能确认 MSIX 卸载完成（0x80073CFA）':''}),
      event('msix-independent',{registered:false}),event('readonly',{preserved:true}));
    assert.equal(assessLab(log,true).complete,true);
    assert.equal(assessLab(log,true).msixRejected,rejected);
    for(const [name,change] of [['msix-in-use',{reportedRemoved:rejected}],['msix-in-use',{retained:false}],
      ['msix-lock-released',{package:'another'}],['msix-independent',{registered:true}],['readonly',{preserved:false}]]){
      const bad=structuredClone(log);
      Object.assign(bad.packets.find(p=>p.event===name).detail,change);
      assert.equal(assessLab(bad,true).complete,false);
      assert.equal(assessLab(bad,true).msixRejected,false);
    }
  }
});

test('0.5.0 requires checked installation identities and valid MSIX permission evidence',()=>{
  const log=cases('msix-lock',['msix','non-targets']);
  log.packets[0].detail.appVersion='0.5.0';
  log.packets[1].detail.version='0.5.0';
  for(const p of log.packets.filter(r=>['first','second'].includes(r.event)))p.detail.title='AI Cleaner · 卸载 AI 工具';
  log.packets.splice(-4,0,
    event('msix-installed',{registered:true,matches:true,fullName:'sample'}),
    event('confirmation-cancelled',{retained:true}),
    event('msix-lock-released',{held:true,released:true,package:'sample'}),
    event('msix-in-use',{reportedRemoved:true,registered:false,retained:true,message:''}),
    event('msix-independent',{registered:false}),event('readonly',{preserved:true}));
  assert.equal(assessLab(log,true).complete,false);
  const perm={expectedFamily:true,bound:true,allowed:true,version:'1.0.0.0'};
  log.packets.splice(-4,0,event('inventory-policy',{partial:[],count:9,removable:8}),event('ui-ready',{}),
    event('msix-permission',perm),event('msix-permission',{...perm}));
  assert.equal(assessLab(log,true).complete,true);
  for(const change of [{bound:false},{allowed:false},{expectedFamily:false}]){
    const bad=structuredClone(log);
    Object.assign(bad.packets.find(p=>p.event==='msix-permission').detail,change);
    assert.equal(assessLab(bad,true).complete,false);
  }
  log.packets.find(p=>p.event==='inventory-policy').detail.partial.push('MSIX');
  assert.equal(assessLab(log,true).complete,false);
});

test('guest keyboard success requires focus, retained installation and an actual refresh',()=>{
  const log=cases('keyboard',['keyboard','non-targets']);
  log.packets[0].detail.run='abcde1234567';
  log.packets.splice(-4,0,
    event('keyboard-ready',{run:'abcde1234567',sample:'@openai/codex'}),
    event('keyboard-picked',{sample:'@openai/codex',exact:true,focused:true}),
    event('keyboard-refreshed',{query:true,selected:true,token:true}),
    event('keyboard-complete',{keys:['Ctrl+F','ArrowDown','F5','Escape'],cleared:true,focus:'search'}));
  assert.ok(assessLab(log,true).complete);
  for(const [event,change] of [['keyboard-ready',{run:'another'}],['keyboard-picked',{focused:false}],
    ['keyboard-refreshed',{token:false}],['keyboard-complete',{keys:['F5']}],['keyboard-complete',{focus:'scroll-list'}]]){
    const bad=structuredClone(log);
    Object.assign(bad.packets.find(p=>p.event===event).detail,change);
    assert.equal(assessLab(bad,true).complete,false);
  }
});
