import {spawn} from 'node:child_process';
import {createServer} from 'node:net';
import {mkdtemp,mkdir,writeFile} from 'node:fs/promises';
import {dirname,join} from 'node:path';
import {tmpdir} from 'node:os';

import {once} from 'node:events';
export const root=await mkdtemp(join(tmpdir(),'aic-qa-'));
export const pause=ms=>new Promise(resolve=>setTimeout(resolve,ms));
export async function write(path, content) {
  await mkdir(dirname(path), {recursive:true});
  await writeFile(path,content);
}
export async function launch(exe, fixture, options={}) {
  if (!fixture) throw Error('The portable smoke test requires an isolated profile.');
  const dir=await mkdtemp(join(root,'ui-'));
  const v=await fixture?.(dir) || {};
  if (![v.USERPROFILE,v.APPDATA,v.LOCALAPPDATA].every(path=>path?.startsWith(dir+'\\'))) throw Error('Profile not isolated');
  const server=createServer();
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const port=server.address().port;
  await new Promise(r=>server.close(r));
  const variables={LOCALAPPDATA:join(dir,'local'),WEBVIEW2_USER_DATA_FOLDER:join(dir,'webview'),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-port='+port,...v};
  await mkdir(variables.LOCALAPPDATA,{recursive:true});
  const env={...process.env};
  for (const k of Object.keys(variables)) {
    for(const old of Object.keys(env))if (old.toLowerCase()===k.toLowerCase())delete env[old];
    if (variables[k]!=null)env[k]=variables[k];
  }
  const started=performance.now();
  const elapsed=()=>Math.round(performance.now()-started);
  const instance=spawn(exe,[],{cwd:dirname(exe),env,windowsHide:true,stdio:'ignore'});
  let ws,seq=0;
  const stop=async()=>{
    if(instance.exitCode===null && instance.signalCode===null){
      const stopped=once(instance,'exit');
      if(ws?.readyState===WebSocket.OPEN) {
        // Let the application and WebView2 release the isolated test profile before disposal.
        ws.send(JSON.stringify({id:++seq,method:'Runtime.evaluate',
          params:{expression:"window.__TAURI__.window.getCurrentWindow().close()"}}));
        await Promise.race([stopped,pause(1800)]);
      }
      if(instance.exitCode===null && instance.signalCode===null) instance.kill();
      await stopped;
    }
    ws?.close();
  };
  try {
    let page, lastPage = '';
    while (elapsed()<(options.timeout||35000)&&!page) {
      if(instance.exitCode!==null)throw Error('App exited: '+instance.exitCode);
      try{
        const pages=await (await fetch('http://127.0.0.1:'+port+'/json/list')).json();
        const desc=pages.map(p=>p.type+' '+p.url.slice(0,80)).join(' | ');
        if(desc!==lastPage) {lastPage=desc;}
        page=pages.find(p=>p.type==='page'&&p.url.includes('tauri.localhost'));
      }catch(e){if(!lastPage&&elapsed()>2500){console.log('Connection',port,e.cause?.code||e.message);lastPage='error';}}
      if(!page) await pause(55);
    }
    if(!page)throw Error('No running AI Cleaner WebView');
    if(new URL(page.webSocketDebuggerUrl).hostname!=='127.0.0.1') throw Error('Expected local WebView2 endpoint');
    ws=new WebSocket(page.webSocketDebuggerUrl);
    await new Promise((resolve,reject)=>{
      ws.addEventListener('open',resolve,{once:true});
      ws.addEventListener('error',reject,{once:true});
    });
    const pending = new Map();
    const errors = [];
    ws.onmessage=({data})=>{
      const msg=JSON.parse(data);
      if(msg.method==='Runtime.exceptionThrown')errors.push(msg.params.exceptionDetails.exception?.description);
      if(!pending.has(msg.id))return;
      const {resolve,reject,timer}=pending.get(msg.id);
      pending.delete(msg.id); clearTimeout(timer);
      if(msg.error||msg.result.exceptionDetails)reject(Error(JSON.stringify(msg.error||msg.result.exceptionDetails)));
      else resolve(msg.result);
    };
    const cdp=(method,params={})=>new Promise((resolve,reject)=>{
      const id=++seq;
      const timer=setTimeout(()=>{pending.delete(id);reject(Error('Timeout: '+method));},45000);
      pending.set(id,{resolve,reject,timer});
      ws.send(JSON.stringify({id,method,params}));
    });
    const js=async expression=>(await cdp('Runtime.evaluate',{expression,awaitPromise:true,returnByValue:true})).result.value;
    const until=async (condition,timeout=45000)=>{
      const since=elapsed();
      while(elapsed()-since<timeout){
        try {if(await js(condition))return elapsed();}
        catch(error){if(!/context|navigat/i.test(error.message))throw error;}
        await pause(50);
      }
      throw Error('Wait for '+condition+' failed. '+await js("document.body.innerText.slice(-550)"));
    };
    const screenshot=async name=>{
      if(process.env.AICLEANER_QA_SCREENSHOTS!=='1' && !name.endsWith('-fail'))return;
      await pause(120);
      const shot=await cdp('Page.captureScreenshot',{format:'png',fromSurface:true});
      await write(join(root,name+'.png'),Buffer.from(shot.data,'base64'));
    };
    const key=async (key,code,modifiers=0)=>{
      const k={key,code:key,windowsVirtualKeyCode:code,modifiers};
      await cdp('Input.dispatchKeyEvent',{...k,type:'keyDown',...(key==='Enter'?{text:'\r'}:{})});
      await cdp('Input.dispatchKeyEvent',{...k,type:'keyUp'});
    };
    const click=async selector=>{
      const box=await js("(()=>{const el=document.querySelector("+JSON.stringify(selector)+");if(!el||el.disabled||!el.getClientRects().length)throw Error('Not clickable: '+ "+JSON.stringify(selector)+");el.scrollIntoView({block:'nearest'});const r=el.getBoundingClientRect();return {x:r.left+r.width/2,y:r.top+r.height/2}})()");
      for(const type of ['mousePressed','mouseReleased']) await cdp('Input.dispatchMouseEvent',{type,...box,button:'left',clickCount:1});
    };
    await cdp('Runtime.enable');
    const boot=await until("Boolean(window.__TAURI__?.core&&document.readyState==='complete'&&document.getElementById('search'))");
    return {dir, js, cdp, key, click, stop, until, screenshot, boot, errors, elapsed, instance, env};
  }catch(error) {await stop();throw error;}
}
