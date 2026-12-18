import assert from 'node:assert/strict';
import fs from 'node:fs';
import vm from 'node:vm';
import {test} from 'node:test';
import path from 'node:path';

const root=path.resolve('web');
const cacheSource=fs.readFileSync('web/pd-editor/web/engine-module-cache.js','utf8');
const hostSource=fs.readFileSync('web/pd-editor/web/editor-host.js','utf8');

test('embedded audio loader uses the shared engine and retries failed downloads',async()=>{
  const base='https://example.test/project/builds/test/';
  const moduleUrl=base+'pd-editor/web/engine-module-cache.js';
  const info=JSON.parse(fs.readFileSync('web/pd-editor/build-info.json','utf8'));
  const requests=[];let fail=true,compiles=0;
  const sandbox=vm.createContext({URL,fetch:async url=>{
    assert.equal(url.href,base+'pd-editor/build-info.json');
    return {json:async()=>info};
  },fetchWithProgress:async url=>{
    requests.push(url.href);
    assert.equal(url.pathname,'/project/builds/test/pd-runtime/engine/pd-engine.wasm');
    assert.equal(url.searchParams.get('v'),info.assets[0].sha256);
    assert(fs.existsSync(path.join(root,'pd-runtime/engine/pd-engine.wasm')));
    if(fail)throw Error('Download failed (404)');
    return {headers:{get:()=> 'application/wasm'}};
  },WebAssembly:{compileStreaming:async()=>{compiles++;return {compiled:true};}}});
  const code=cacheSource.replace(/^import .*;\r?\n/gm,'').replace('export function','function').replaceAll('import.meta.url',JSON.stringify(moduleUrl));
  vm.runInContext(code,sandbox);
  await assert.rejects(vm.runInContext('Promise.all([engineModule(),engineModule()])',sandbox),/404/);
  assert.equal(requests.length,1,'concurrent callers share a download');
  fail=false;
  const loaded=await vm.runInContext('engineModule()',sandbox);
  assert.equal(loaded.workletUrl.pathname,'/project/builds/test/pd-editor/web/pd-worklet.js');
  assert(fs.existsSync(path.join(root,'pd-editor/web/pd-worklet.js')));
  await vm.runInContext('engineModule()',sandbox);
  assert.equal(requests.length,2,'failure retries once and success remains cached');
  assert.equal(compiles,1);
  const worklet=fs.readFileSync('web/pd-editor/web/pd-worklet.js','utf8');
  for(const specifier of ['../../pd-runtime/engine/pd-engine.js','../../pd-runtime/live-engine.js']){
    assert(worklet.includes(specifier));
    assert(fs.existsSync(path.resolve(root,'pd-editor/web',specifier)));
  }
});

test('failed audio startup clears the context and ignores stale resume errors',async()=>{
  const logs=[];const contexts=[];let fail=true;
  class AudioContext {
    state='suspended';
    constructor(){contexts.push(this);this.audioWorklet={addModule:async()=>{}};}
    resume(){return new Promise((resolve,reject)=>{this.resumeReject=reject;});}
    close(){this.state='closed';this.resumeReject?.(Error('AudioContext is closed.'));return Promise.resolve();}
    createGain(){return {gain:{value:0},connect(){}};}
  }
  const sandbox=vm.createContext({AudioContext,AudioWorkletNode:class{port={};connect(){}},
    engineModule:async()=>{if(fail)throw Error('Download failed (404)');return {wasmModule:{},workletUrl:'worklet.js'};},
    waitFor:()=>Promise.resolve(),log:text=>logs.push(text),saveBrowserAudition(){},queueMicrotask,
  });
  vm.runInContext('let context,node,engineLoaded=false,libraryMounted=false,editorActive=true,dspRequested=true,outputGain,outputMuted=false,outputVolume=1,sessionDisposed=false;',sandbox);
  vm.runInContext(hostSource.slice(hostSource.indexOf('function resumeAudio(){'),hostSource.indexOf('export function setEditorActive')),sandbox);
  vm.runInContext(hostSource.slice(hostSource.indexOf('async function initAudio(){'),hostSource.indexOf('async function loadPatch(')),sandbox);
  await assert.rejects(vm.runInContext('initAudio()',sandbox),/404/);
  assert.equal(contexts[0].state,'closed');
  assert.equal(vm.runInContext('context',sandbox),null);
  assert.deepEqual(logs,[],'cleanup must not report a stale resume error');
  fail=false;await vm.runInContext('initAudio()',sandbox);
  assert.equal(contexts.length,2);
  vm.runInContext("context.state='closed';engineLoaded=true;libraryMounted=true",sandbox);
  await vm.runInContext('initAudio()',sandbox);
  assert.equal(contexts.length,3,'an externally closed context can be recreated');
  assert.equal(vm.runInContext('engineLoaded',sandbox),false);
});
