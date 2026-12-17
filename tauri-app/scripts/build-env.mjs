import {execFileSync} from 'node:child_process';
import {dirname, join, resolve} from 'node:path';
import {homedir} from 'node:os';
import {fileURLToPath} from 'node:url';
import {readFileSync} from 'node:fs';

export const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
export const rust = join(root, 'src-tauri');
export const target = execFileSync('rustc', ['--print', 'host-tuple'], {cwd:rust,encoding:'utf8',windowsHide:true}).trim();
if (!/^x86_64-pc-windows-(gnu|msvc)$/.test(target)) throw Error('A Windows x64 Rust toolchain is required.');
const flags = [];
if(target.endsWith('gnu')) {
  const config = readFileSync(join(rust, '.cargo', 'config.toml'), 'utf8');
  const args = config.match(/^rustflags\s*=\s*(\[.*\])/m)?.[1];
  if(!args) throw Error('Missing GNU linker flags in src-tauri/.cargo/config.toml');
  flags.push(...JSON.parse(args),'-C','link-arg=--threads=1');
}
// Avoid embedding the builder's username or checkout path in diagnostics inside the EXE.
for (const [from,to] of [[homedir(),'/build/home'], [process.env.CARGO_HOME || join(homedir(),'.cargo'),'/build/cargo'],[root,'/build/ai-cleaner']]) {
  for (const value of new Set([resolve(from),resolve(from).replaceAll('\\','/')])) {
    flags.push('--remap-path-prefix='+value+'='+to);
  }
}
export const env = {...process.env,CARGO_BUILD_JOBS:process.env.CARGO_BUILD_JOBS||'3',
  CARGO_ENCODED_RUSTFLAGS:flags.join('\x1f'),CARGO_TERM_COLOR:'never'};
for (const key of Object.keys(env)) {
  if (/^(CARGO_BUILD_TARGET|RUSTFLAGS|AICLEANER_RULES_(OFFLINE|BASE_URL|PUBLIC_KEY))$/i.test(key)) delete env[key];
}
export function cargo(...args){
  // Cargo alone does not select the Tauri production protocol, even with --release.
  if(args.includes('--release')) args.splice(1,0,'--features','custom-protocol');
  execFileSync('cargo',args,{cwd:rust,stdio:'inherit',env,windowsHide:true});
}
