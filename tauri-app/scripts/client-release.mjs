// Local desktop channel maintenance. Never shares the catalog key, writes a
// plaintext private key, executes a package, or uploads files.
import {createHash, createPrivateKey, createPublicKey, generateKeyPairSync, sign, verify} from 'node:crypto';
import {execFileSync,spawnSync} from 'node:child_process';
import {constants,existsSync,lstatSync,readFileSync,writeFileSync,mkdirSync,renameSync,copyFileSync} from 'node:fs';
import {dirname,join,resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import assert from 'node:assert/strict';

const root=resolve(dirname(fileURLToPath(import.meta.url)),'..');
const configPath=join(root,'src-tauri','updates','production.json');
const baseUrl='https://down1982.github.io/ai-cleaner-rules/v1/client/windows-x64/stable';
const route='v1/client/windows-x64/stable';
const domain=Buffer.from('AI Cleaner desktop Windows x64 v1\0');
// MSIX can virtualize LocalAppData. Resolve only known, local directories,
// then require the existing key to match the public key compiled into the app.
const local=process.env.LOCALAPPDATA||'';
const standard=join(local,'AI-Cleaner-Signing');
const packaged=join(local,'Packages','OpenAI.Codex_2p2nqsd0c76g0','LocalCache','Local','AI-Cleaner-Signing');
const keydir=process.env.AICLEANER_CLIENT_SIGNING_DIR ||
  (!existsSync(join(standard,'desktop-v1.dpapi')) && existsSync(join(packaged,'desktop-v1.dpapi')) ? packaged : standard);
const secret=join(keydir,'desktop-v1.dpapi');
const json=file=>JSON.parse(readFileSync(file,'utf8'));
const version=json(join(root,'package.json')).version;
const filename='AI-Cleaner-tauri-'+version+'-windows-x64.zip';
const archive=join(root,'dist',filename);
const output=join(root,'dist','client-channel',route);
const manifestPath=join(output,'manifest.json');
const zipPath=join(output,'packages',filename);
const hash=b=>createHash('sha256').update(b).digest('hex');
const now=()=>Math.floor(Date.now()/1000);
const maxBytes=64*1024*1024;
const maxAge=90*86400;
const pubHex=key=>Buffer.from(key.export({format:'jwk'}).x,'base64url').toString('hex');

function checkLocalKeys() {
  assert.equal(process.platform,'win32');
  assert.ok(process.env.LOCALAPPDATA && process.env.SystemRoot);
  assert.ok(/^[A-Za-z]:\\/.test(keydir)&&!resolve(keydir).toLowerCase().startsWith(root.toLowerCase()+'\\'));
  const absolute=resolve(keydir).toLowerCase();
  const checkout=dirname(root).toLowerCase();
  assert.ok(absolute!==checkout&&!absolute.startsWith(checkout+'\\'),'密钥目录必须在仓库之外。');
  assert.ok(absolute.startsWith(resolve(local).toLowerCase()+'\\'),'只允许本机 LocalAppData 中的签名目录。');
  for(let path=absolute;path!==dirname(path);path=dirname(path)){
    if(existsSync(path))assert.ok(!lstatSync(path).isSymbolicLink()&&lstatSync(path).isDirectory(),'签名目录不得包含链接。');
  }
}

// DPAPI is bound to the Windows account. Inputs and output use inherited
// binary pipes, never arguments, terminal output, environment or temp files.
function dpapi(op,bytes) {
  checkLocalKeys();
  assert.ok(op==='Protect'||op==='Unprotect');
  const program=join(process.env.SystemRoot,'System32','WindowsPowerShell','v1.0','powershell.exe');
  const ps=[
    "$ErrorActionPreference='Stop'",
    "Add-Type -AssemblyName System.Security",
    "$m=[IO.MemoryStream]::new()",
    "[Console]::OpenStandardInput().CopyTo($m)",
    "$e=[Text.Encoding]::UTF8.GetBytes('AI Cleaner desktop signing key v1')",
    "$b=[Security.Cryptography.ProtectedData]::"+op+"($m.ToArray(),$e,[Security.Cryptography.DataProtectionScope]::CurrentUser)",
    "[Console]::OpenStandardOutput().Write($b,0,$b.Length)",
    "[Array]::Clear($b,0,$b.Length);$m.Dispose()"
  ].join(';');
  const result=spawnSync(program,['-NoLogo','-NoProfile','-NonInteractive','-Command',ps],
    {input:bytes,windowsHide:true,timeout:12000,maxBuffer:8192,stdio:['pipe','pipe','pipe']});
  if(result.status!==0||!result.stdout?.length)throw Error('无法使用当前 Windows 用户的 DPAPI 密钥保护服务。');
  return result.stdout;
}
function init() {
  checkLocalKeys();
  if(existsSync(secret)||existsSync(configPath))throw Error('已有客户端密钥或公钥配置，拒绝覆盖。');
  const pair=generateKeyPairSync('ed25519');
  const publicKey=pubHex(pair.publicKey);
  const pkcs8=pair.privateKey.export({format:'der',type:'pkcs8'});
  let encrypted;
  try {encrypted=dpapi('Protect',pkcs8);}finally{pkcs8.fill(0);}
  const probe=dpapi('Unprotect',encrypted);
  try {
    const key=createPrivateKey({key:probe,type:'pkcs8',format:'der'});
    if(pubHex(createPublicKey(key))!==publicKey)throw Error('本地密钥自检失败。');
  }finally{probe.fill(0);}
  mkdirSync(keydir,{recursive:true});
  mkdirSync(dirname(configPath),{recursive:true});
  writeFileSync(secret,encrypted,{flag:'wx',mode:0o600});
  writeFileSync(configPath,JSON.stringify({baseUrl,publicKey},null,2)+'\n',{flag:'wx'});
  console.log('已生成独立的客户端公钥，私钥仅在本机由当前 Windows 账户保护。');
}
function publicKey() {
  const conf=json(configPath);
  assert.equal(conf.baseUrl,baseUrl);
  assert.match(conf.publicKey,/^[0-9a-f]{64}$/);
  assert.notEqual(conf.publicKey,json(join(root,'src-tauri','rules','production.json')).publicKey);
  return createPublicKey({format:'jwk',key:{kty:'OKP',crv:'Ed25519',x:Buffer.from(conf.publicKey,'hex').toString('base64url')}});
}
function withSigningKey(use) {
  const key=publicKey();
  checkLocalKeys();
  const file=lstatSync(secret);
  assert.ok(file.isFile()&&!file.isSymbolicLink()&&file.size<=8192);
  const bytes=dpapi('Unprotect',readFileSync(secret));
  try {
    const privateKey=createPrivateKey({key:bytes,type:'pkcs8',format:'der'});
    if(!createPublicKey(privateKey).equals(key))throw Error('本机密钥不属于当前客户端通道。');
    return use(privateKey);
  }finally{bytes.fill(0);}
}
function signed(payload) {
  return withSigningKey(privateKey=>{
    const signature=sign(null,Buffer.concat([domain,Buffer.from(payload)]),privateKey).toString('hex');
    return Buffer.from(JSON.stringify({payload,signature})+'\n');
  });
}

function check(envelope,zip) {
  assert.ok(envelope.length<=16384 && zip.length>0 && zip.length<=maxBytes);
  const signedManifest=JSON.parse(envelope);
  const {payload,signature}=signedManifest;
  assert.deepEqual(Object.keys(signedManifest).sort(),['payload','signature']);
  assert.equal(typeof payload,'string');
  assert.match(signature,/^[0-9a-f]{128}$/);
  assert.ok(verify(null,Buffer.concat([domain,Buffer.from(payload)]),publicKey(),Buffer.from(signature,'hex')),'客户端清单签名无效。');
  const m=JSON.parse(payload);
  assert.deepEqual(Object.keys(m).sort(),['bytes','channel','expiresAt','notes','platform','publishedAt','schema','sha256','version']);
  assert.ok(m.schema===1 && m.channel==='stable' && m.platform==='windows-x64');
  assert.match(m.version,/^(0|[1-9]\d{0,4})\.(0|[1-9]\d{0,4})\.(0|[1-9]\d{0,4})$/);
  assert.ok(m.version.split('.').every(s=>+s<=65535)&&m.version===version);
  assert.ok(Number.isSafeInteger(m.publishedAt)&&Number.isSafeInteger(m.expiresAt)&&m.publishedAt>0);
  assert.ok(m.expiresAt>m.publishedAt&&m.publishedAt<=now()+300&&m.expiresAt>now()&&m.expiresAt-m.publishedAt<=maxAge);
  assert.ok(typeof m.notes==='string'&&[...m.notes].length<=600&&!/[\x00-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069]/u.test(m.notes));
  assert.equal(m.sha256,hash(zip));
  assert.equal(m.bytes,zip.length);
  assert.equal(m.sha256,hash(readFileSync(archive)));
  return m;
}
function prepare() {
  execFileSync(process.execPath,[join(root,'scripts','release-windows.mjs'),'--verify-only'],
    {cwd:root,stdio:'inherit',windowsHide:true});
  const notes=readFileSync(join(root,'docs','客户端更新说明.txt'),'utf8').trim();
  const zip=readFileSync(archive);
  const publishedAt=now();
  const raw=signed(JSON.stringify({schema:1,channel:'stable',platform:'windows-x64',version,
    publishedAt,expiresAt:publishedAt+maxAge,bytes:zip.length,sha256:hash(zip),notes}));
  check(raw,zip);
  mkdirSync(dirname(zipPath),{recursive:true});
  if(existsSync(zipPath)) {
    if(hash(readFileSync(zipPath))!==hash(zip))throw Error('同一个版本已有不同的 ZIP。请使用新的版本号。');
  } else {
    copyFileSync(archive,zipPath,constants.COPYFILE_EXCL);
  }
  check(raw,readFileSync(zipPath));
  const partial=manifestPath+'.'+process.pid+'.tmp';
  writeFileSync(partial,raw,{flag:'wx'});
  renameSync(partial,manifestPath);
  console.log('仅在本机暂存更新。未发布到公网。');
}
async function download(path,limit) {
  const reply=await fetch(baseUrl+'/'+path,{redirect:'error',signal:AbortSignal.timeout(30000)});
  if(reply.status!==200)throw Error('更新通道返回 HTTP '+reply.status);
  const chunks=[];
  let length=0;
  for await(const chunk of reply.body) {
    length+=chunk.length;
    if(length>limit)throw Error('响应过大。');
    chunks.push(chunk);
  }
  return Buffer.concat(chunks);
}
async function run(){
  const action=process.argv[2];
  if(process.argv.length!==3||!['init','check-key','prepare','verify','verify-online'].includes(action))throw Error('请指定 init、check-key、prepare、verify 或 verify-online。');
  if(action==='init')return init();
  if(action==='check-key')return withSigningKey(()=>console.log('本机更新签名密钥与内置公钥匹配。'));
  if(action==='prepare')prepare();
  const online=action==='verify-online';
  const raw=online?await download('manifest.json',16384):readFileSync(manifestPath);
  if(online)assert.equal(hash(raw),hash(readFileSync(manifestPath)),'在线清单与本地准备发布的清单不一致。');
  const zip=online?await download('packages/'+filename,maxBytes):readFileSync(zipPath);
  const status=check(raw,zip);
  console.log(JSON.stringify({source:online?'HTTPS':'local',version,bytes:status.bytes,sha256:status.sha256,
    validUntil:new Date(status.expiresAt*1000).toISOString(),verified:true}));
}
run().catch(error=>{console.error(error.message);process.exitCode=1;});
