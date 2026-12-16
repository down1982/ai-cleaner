import {execFileSync} from 'node:child_process';
import {readFileSync,readdirSync} from 'node:fs';
import {dirname,join} from 'node:path';
import {createHash} from 'node:crypto';
import {root, rust, target, env} from './build-env.mjs';

const read=file=>readFileSync(file,'utf8').replace(/\r\n/g,'\n').trim();
const capture=(command,args)=>execFileSync(command,args,{cwd:rust,env,windowsHide:true,encoding:'utf8',maxBuffer:32*1024*1024}).trim();
const fromCrate=(p,name)=>read(join(dirname(p.manifest_path),name));

// Include the applicable Cargo dependency graph, including build tooling. De-duplicate identical text only.
export function notices(){
  const {packages}=JSON.parse(capture('cargo',['metadata','--locked','--offline','--format-version','1','--filter-platform',target]));
  const installed=packages.filter(p=>p.source).sort((a,b)=>a.name.localeCompare(b.name)||a.version.localeCompare(b.version));
  const texts=new Map();
  const lines=[
    'AI Cleaner  |  Third-party notices',
    '',
    'This list covers the Windows dependency graph including build tools. Identical license texts are shared.',
    'The original unmodified source of each crate is available at the version-specific archive URL below.',
    'WebView2Loader.dll is a Microsoft component. The WebView2 Runtime is installed separately.',
    'Microsoft WebView2 SDK terms: https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47/License',
    'Rust toolchain: '+capture('rustc',['--version']),
    'https://www.rust-lang.org/policies/licenses',
    '',
    'Components and license references',''
  ];
  function remember(text) {
    if(text.length<25 || text.includes('\u0000')) throw Error('Invalid license content');
    const digest=createHash('sha256').update(text).digest('hex');
    if (!texts.has(digest)) texts.set(digest,{text,tag:'L'+(texts.size+1)});
    return texts.get(digest).tag;
  }
  const sysroot=capture('rustc',['--print','sysroot']);
  const loaderRefs=['LICENSE','NOTICE'].map(part=>remember(read(join(root,'scripts/licenses','Microsoft.Web.WebView2-1.0.3800.47-'+part+'.txt'))));
  lines.push('Microsoft.Web.WebView2 1.0.3800.47 / WebView2Loader.dll  ['+loaderRefs.join(', ')+']','');
  const rustRef=['MIT','Apache-2.0'].map(name=>remember(read(join(sysroot,'share/doc/rust/licenses',name+'.txt'))));
  lines.push('Rust standard library  ['+rustRef.join(', ')+']',
    'Additional notices: https://doc.rust-lang.org/stable/copyright.html','');
  for(const p of installed) {
    if (!p.license || !p.source.startsWith('registry+')) throw Error('Review license for '+p.name);
    const references=[];
    const files=readdirSync(dirname(p.manifest_path),{withFileTypes:true}).filter(f=>f.isFile()&&/^(licen[sc]e|copying|notice|copyright|unlicense)/i.test(f.name));
    for (const file of files.sort((a,b)=>a.name.localeCompare(b.name))) {
      const text=fromCrate(p,file.name);
      if (text.length>=25) references.push(remember(text));
    }
    if (!references.length) {
      // These crates refer to a repository-wide license omitted from their crate archive.
      if (/^webview2-com(-sys|-macros)?$/.test(p.name) && p.repository==='https://github.com/wravery/webview2-rs' && p.license==='MIT')
        references.push(remember(read(join(root,'scripts/licenses/webview2-rs.txt'))));
      else if(p.name==='alloc-stdlib' && p.license==='BSD-3-Clause')
        references.push(remember(read(join(root,'scripts/licenses/alloc-stdlib.txt'))));
      else if(p.name==='selectors' && p.license==='MPL-2.0')
        references.push(remember(fromCrate(installed.find(pkg=>pkg.name==='cssparser'),'LICENSE')));
      else throw Error('Missing third-party notice for '+p.name);
    }
    lines.push(p.name+' '+p.version+'  |  '+p.license+'  ['+references.join(', ')+']',
      'https://static.crates.io/crates/'+p.name+'/'+p.name+'-'+p.version+'.crate');
  }
  lines.push('','License texts');
  for(const item of texts.values())lines.push('','--- '+item.tag+' ---','',item.text);
  return lines.join('\r\n')+'\r\n';
}
