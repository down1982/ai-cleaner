import {execFileSync} from 'node:child_process';
import {existsSync,readFileSync,writeFileSync,copyFileSync,readdirSync,mkdirSync,mkdtempSync,renameSync,lstatSync,realpathSync} from 'node:fs';
import {join,resolve,basename,dirname} from 'node:path';
import {homedir} from 'node:os';
import {createHash} from 'node:crypto';
import assert from 'node:assert/strict';
import {root,rust,env,cargo} from './build-env.mjs';
import {notices} from './notices.mjs';

const options=new Set(process.argv.slice(2));
for(const arg of options) if(!['--verify-only','--require-signed','--replace-trial','--smoke'].includes(arg)) {
  throw Error('Usage: npm run release:windows -- [--verify-only] [--require-signed] [--replace-trial] [--smoke]');
}
const json=name=>JSON.parse(readFileSync(join(root,name),'utf8'));
const version=json('package.json').version;
const dist=join(root,'dist');
const name='AI-Cleaner-tauri-'+version+'-windows-x64';
const folder=join(dist,name);
const zip=folder+'.zip';
const published=[folder,zip,zip+'.sha256'];
const checksum=path=>createHash('sha256').update(readFileSync(path)).digest('hex');
const expected=['AI-Cleaner.exe','WebView2Loader.dll','使用说明.txt','ThirdPartyNotices.txt'].sort();
const signed=options.has('--require-signed');
const verifyOnly=options.has('--verify-only');
const temp=join(root,'.tmp');

function identity(action,dir) {
  const system=join(process.env.SystemRoot,'System32','WindowsPowerShell','v1.0','powershell.exe');
  // A build launched in PowerShell 7 can otherwise load incompatible modules in Windows PowerShell 5.
  const psEnv=Object.fromEntries(Object.entries(process.env).filter(([name])=>name.toLowerCase()!=='psmodulepath'));
  psEnv.PSModulePath=join(dirname(system),'Modules');
  const result=execFileSync(system,['-NoLogo','-NoProfile','-NonInteractive','-File',join(root,'scripts','portable.ps1'),
    '-Action',action,'-Version',version,'-Folder',dir,'-Zip',dir+'.zip',...(signed?['-RequireSigned']:[])],
    {windowsHide:true,cwd:root,env:psEnv,encoding:'utf8',stdio:['ignore','pipe','inherit']});
  return JSON.parse(result);
}
function binary(path){
  const data=readFileSync(path);
  assert.equal(data.toString('ascii',0,2),'MZ','Not a PE file');
  const pe=data.readUInt32LE(60);
  assert.equal(data.readUInt32LE(pe),0x00004550);
  assert.equal(data.readUInt16LE(pe+4),0x8664,'Not Windows x64');
  assert.equal(data.readUInt16LE(pe+24),0x20b,'Not a PE32+ image');
  if (path.toLowerCase().endsWith('.exe')) {
    assert.equal(data.readUInt16LE(pe+24+68),2,'Expected Windows GUI subsystem');
    const text=data.toString('latin1');
    const wide=data.toString('utf16le');
    for(const term of [root,homedir(),homedir().replaceAll('\\','/'),'-----BEGIN PRIVATE KEY-----','rules-ed25519.pem']) {
      if(text.toLowerCase().includes(term.toLowerCase())||wide.toLowerCase().includes(term.toLowerCase())) {
        throw Error('Release binary contains a local developer path or private-key marker. Inspect release flags.');
      }
    }
    assert.ok(text.includes(json('src-tauri/rules/production.json').baseUrl),'Expected production rule service');
  }
}
function checkFolder(dir) {
  assert.equal(lstatSync(dir).isSymbolicLink(),false,'Release folder must be local');
  assert.deepEqual(readdirSync(dir).sort(),expected);
  for(const file of expected)assert.ok(lstatSync(join(dir,file)).isFile(),'Expected ordinary release files');
  binary(join(dir,'AI-Cleaner.exe'));
  binary(join(dir,'WebView2Loader.dll'));
  assert.equal(checksum(join(dir,'WebView2Loader.dll')),'86545b66cdb0603bc26b626fb9ad610cb6e71f28d468f5ea66df23b03dda96d5',
    'WebView2 SDK loader changed. Verify the SDK and refresh its notices.');
  const guide=readFileSync(join(dir,'使用说明.txt'),'utf8');
  assert.ok(guide.includes(version)&&guide.includes('卸载 AI 工具')&&guide.includes('检查软件更新')&&guide.includes('恢复到新目录')&&!guide.includes('{{'));
  for(const file of expected.filter(x=>x.endsWith('.txt'))) {
    const text=readFileSync(join(dir,file),'utf8');
    assert.ok(!text.includes(homedir())&&!text.includes('-----BEGIN PRIVATE KEY-----'),'Unexpected personal data in release notes');
  }
}
function verify(dir) {
  checkFolder(dir);
  const archive=dir+'.zip';
  const digest=checksum(archive);
  const sidecar=readFileSync(archive+'.sha256','utf8').trim();
  assert.equal(sidecar,digest+'  '+basename(archive),'ZIP hash or filename mismatch');
  const info=identity('Verify',dir);
  if(info.status==='NotSigned')assert.match(readFileSync(join(dir,'使用说明.txt'),'utf8'),/未.*签名/);
  console.log(JSON.stringify({archive,sha256:digest,version,files:expected,signature:info},null,2));
}
function checkVersion() {
  assert.match(version,/^\d+\.\d+\.\d+$/);
  const lock=json('package-lock.json');
  for(const actual of [lock.version,lock.packages[''].version,json('src-tauri/tauri.conf.json').version,
      readFileSync(join(rust,'Cargo.toml'),'utf8').match(/^version = "([^"]+)"/m)?.[1],
      readFileSync(join(rust,'Cargo.lock'),'utf8').match(/name = "ai-cleaner"\r?\nversion = "([^"]+)"/)?.[1]]) {
    assert.equal(actual,version,'Package and Windows versions must match');
  }
  assert.equal(json('src-tauri/tauri.conf.json').app.windows.find(w=>w.label==='main')?.title,
    'AI Cleaner · 卸载 AI 工具','Check the product description on the native window');
  const files=readdirSync(join(root,'src')).sort();
  assert.deepEqual(files,['app.js','backup.js','dialogs.js','icon.png','index.html','shared.js','styles.css'].sort(),
    'Review the contents of frontendDist before shipping');
  for(const file of files.filter(f=>f.endsWith('.js')))execFileSync(process.execPath,['--check',join(root,'src',file)],{stdio:'inherit'});
}
function smoke(dir) {
  execFileSync(process.execPath,[join(root,'scripts','qa','portable.mjs'),dir+'.zip'],{cwd:root,stdio:'inherit',windowsHide:true});
}
// WebView2 and on-access scanning may keep a just-closed trial directory
// busy for a few seconds. Only retry transient failures. Don't stop other
// programs, overwrite a destination or remove anything that is still in use.
function moveTrialItem(from,to) {
  const backoff=[100,200,400,800,1600,2400];
  const signal=new Int32Array(new SharedArrayBuffer(4));
  for(let i=0;;i++) {
    for(const path of [from,to]) {
      let parent=realpathSync.native(dirname(path));
      if(basename(parent)===name){
        assert.ok(expected.includes(basename(path)),'Unexpected portable file');
        parent=dirname(parent);
      }else{
        assert.ok(published.some(file=>basename(file)===basename(path)),'Unexpected release file');
      }
      const base=dirname(parent);
      if(parent.toLowerCase()!==realpathSync.native(dist).toLowerCase()&&
          (base.toLowerCase()!==realpathSync.native(temp).toLowerCase()||!/^(windows|prior-trial)-[a-z0-9]+$/i.test(basename(parent)))) {
        throw Error('Unexpected release directory');
      }
    }
    if(lstatSync(from).isSymbolicLink()||existsSync(to))throw Error('Refusing to replace a link or overwrite another build.');
    try {
      renameSync(from,to);
      return;
    } catch(error) {
      if(i>=backoff.length||!['EBUSY','EPERM','EACCES'].includes(error.code)) throw error;
      if(i===0)console.warn('Windows is still using '+basename(from)+'. Waiting briefly before retrying.');
      Atomics.wait(signal,0,0,backoff[i]);
    }
  }
}

function packageTrial() {
  const previous=published.filter(existsSync);
  if(previous.length && !options.has('--replace-trial')) throw Error('This version already exists. Verify it with --verify-only or retain it as a snapshot with --replace-trial.');
  if(previous.length && (previous.length!==3 || previous.some(path=>lstatSync(path).isSymbolicLink()))) throw Error('Review incomplete or linked distribution files before proceeding.');
  if(previous.length && identity('Check',folder).status!=='NotSigned') throw Error('Refusing to replace a signed release.');
  console.log('Checking Windows client '+version+'...');
  cargo('fmt','--check');
  cargo('clippy','--release','--locked','--offline','--all-targets','--','-D','warnings');
  cargo('test','--release','--lib','--locked','--offline');
  cargo('build','--release','--locked','--offline');
  mkdirSync(temp,{recursive:true});
  mkdirSync(dist,{recursive:true});
  for(const base of [temp,dist])assert.equal(dirname(realpathSync.native(base)).toLowerCase(),realpathSync.native(root).toLowerCase());
  const work=mkdtempSync(join(temp,'windows-'));
  const trial=join(work,name);
  mkdirSync(trial);
  const output=resolve(rust,env.CARGO_TARGET_DIR||'target','release');
  copyFileSync(join(output,'ai-cleaner.exe'),join(trial,'AI-Cleaner.exe'));
  copyFileSync(join(output,'WebView2Loader.dll'),join(trial,'WebView2Loader.dll'));
  const status=identity('Check',trial);
  const guide=readFileSync(join(root,'docs','使用说明.template.txt'),'utf8')
    .replaceAll('{{VERSION}}',version)
    .replaceAll('{{SIGNATURE}}',status.status==='NotSigned'?
      '本试用版主程序未做 Windows 代码签名。仅使用可信来源的压缩包并核对发布者提供的 SHA-256。遇到安全警告或来源不明时，请停止运行并向提供者核实。':
      '请核对 Windows 发布者信息和压缩包的 SHA-256。')
    .replace(/\r?\n/g,'\r\n');
  writeFileSync(join(trial,'使用说明.txt'),'\ufeff'+guide);
  writeFileSync(join(trial,'ThirdPartyNotices.txt'),'\ufeff'+notices());
  checkFolder(trial);
  identity('Create',trial);
  writeFileSync(trial+'.zip.sha256',checksum(trial+'.zip')+'  '+name+'.zip\r\n');
  verify(trial);
  if(options.has('--smoke'))smoke(trial);
  const moved=[];
  const move=(source,target)=>{
    moveTrialItem(source,target);
    moved.push([source,target]);
  };
  try {
    if(previous.length) {
      // An idle terminal or shell can retain a directory handle long after the
      // app exits. Only move the four verified files. A busy executable still
      // blocks replacement. Restore every completed move on failure.
      const snapshot=mkdtempSync(join(temp,'prior-trial-'));
      const archived=join(snapshot,name);
      mkdirSync(archived);
      checkFolder(folder);
      assert.equal(identity('Check',folder).status,'NotSigned','Refusing to replace a signed release');
      const order=['AI-Cleaner.exe',...expected.filter(file=>file!=='AI-Cleaner.exe')];
      for(const file of order)move(join(folder,file),join(archived,file));
      for(const item of [zip,zip+'.sha256'])move(item,join(snapshot,basename(item)));
      console.log('Preserved the previous trial in '+snapshot);
      // Publish the launcher last so it cannot run with a different loader.
      for(const file of order.reverse())move(join(trial,file),join(folder,file));
    } else {
      move(trial,folder);
    }
    for(const item of [zip,zip+'.sha256'])move(join(work,basename(item)),item);
    verify(folder);
  } catch(e) {
    for(const [src,dst] of moved.reverse())if(existsSync(dst)&&!existsSync(src))moveTrialItem(dst,src);
    throw e;
  }
}
try {
  checkVersion();
  if(verifyOnly) {verify(folder);if(options.has('--smoke'))smoke(folder);}
  else packageTrial();
} catch(error) {
  console.error('Windows release stopped. '+error.message);
  process.exitCode=1;
}
