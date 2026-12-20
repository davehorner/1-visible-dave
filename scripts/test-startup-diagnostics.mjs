import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';
const recovery = readFileSync(new URL('../crates/viewer/src/web_recovery.rs',import.meta.url),'utf8');
const code = recovery.slice(recovery.indexOf('async function bounded('),recovery.indexOf('export function setViewerView')).replace('export async','async');
async function check(secure,gpu){
  const messages=[];
  const env={GPUBufferUsage:{COPY_DST:8},navigator:{gpu},isSecureContext:secure,graphicsNotice:m=>messages.push(m),
    setTimeout:(fn,ms)=>{if(ms!==3000)queueMicrotask(fn);},clearTimeout(){},console:{warn(){}},queueMicrotask};
  vm.runInNewContext(code,env);
  assert.equal(await env.waitForGpuReady(),false);
  return messages.at(-1);
}
test('insecure pages and missing WebGPU give different guidance',async()=>{
  assert.match(await check(false,null),/HTTPS/);
  assert.match(await check(true,null),/WebGPU is unavailable/);
});
test('adapter failure is identified separately',async()=>{
  assert.match(await check(true,{requestAdapter:async()=>null}),/adapter failed/);
});
test('missing audio worklet is visible even when WebGPU is present',()=>{
  const html=readFileSync(new URL('../web/index.html',import.meta.url),'utf8');
  const script=html.slice(html.indexOf('const diagnostics ='),html.indexOf('function visibleDaveStartupError'));
  const badge={style:{}};
  vm.runInNewContext(script,{window:{isSecureContext:true},navigator:{gpu:{}},location:{search:''},
    URLSearchParams,document:{createElement:()=>badge,body:{append(){}}}});
  assert.equal(badge.hidden,false);
  assert.match(badge.textContent,/AudioWorklet unavailable/);
});

test('device and command queue failures identify the failed stage',async()=>{
  const adapter = requestDevice => ({requestAdapter:async()=>({requestDevice})});
  assert.match(await check(true,adapter(async()=>{throw Error('device failed')})), /device failed/);
  assert.match(await check(true,adapter(async()=>({
    createBuffer(){throw Error('queue failed')},destroy(){}
  }))), /queue failed/);
});
