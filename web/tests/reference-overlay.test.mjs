import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import vm from 'node:vm';

const source=readFileSync(new URL('../../crates/viewer/src/reference_video.rs',import.meta.url),'utf8');
const start=source.indexOf(' const frames=new Map();');
const script=source.slice(start,source.indexOf('"#)]',start)).replace(/export function /g,'function ');

test('loading controllers initialize invisibly and ready video overlays always pass input through',()=>{
  const appended=[],messages=[];
  const document={baseURI:'https://example.test/project/',hidden:false,body:{append:e=>appended.push(e)},addEventListener(){},createElement(tag){
    return {tag,style:{},append(){},addEventListener(){},remove(){},contentWindow:{postMessage:m=>messages.push(m)}};
  }};
  const sandbox=vm.createContext({URL,Map,JSON,document,location:{origin:'https://example.test'},window:{addEventListener(){}},requestAnimationFrame(){}});
  vm.runInContext(script,sandbox);
  sandbox.showReference(0,10,20,320,220,JSON.stringify({running:false,audible:false,suspend:true}),false);
  assert.equal(appended.length,1,'a controller is created even while loading');
  const host=appended[0];
  assert.equal(host.style.visibility,'visible','iframe initialization must not be deferred by visibility:hidden');
  assert.equal(host.style.opacity,'0');
  assert.equal(host.style.pointerEvents,'none');
  assert.equal(messages.at(-1).state.suspend,true);
  sandbox.concealReference(0,JSON.stringify({running:true,audible:true,suspend:false,ready:false}));
  assert.equal(host.style.opacity,'0');
  assert.equal(host.style.display,'block');
  assert.equal(messages.at(-1).state.running,true);
  assert.equal(messages.at(-1).state.audible,true);
  assert.equal(messages.at(-1).state.suspend,false);
  sandbox.showReference(0,10,20,320,220,JSON.stringify({running:true,audible:true,suspend:false}),true);
  assert.equal(appended.length,1,'reuse the prepared player');
  assert.equal(host.style.visibility,'visible');
  assert.equal(host.style.opacity,'0.5','ready videos blend equally with the MRI underneath');
  assert.equal(host.style.pointerEvents,'none');
  sandbox.hideReference(0,false);
  assert.equal(host.style.display,'none');
  assert.equal(messages.at(-1).state.suspend,true);
  assert(!source.includes('Loading reference video'),'the MRI must not be covered by a loading placeholder');
});

test('Android shares one playback document and repositions existing players without reloading',()=>{
 const page=readFileSync(new URL('../../android/app/src/main/assets/reference-host.html',import.meta.url),'utf8');
 const script=page.match(/<script>([\s\S]*?)<\/script>/)[1];
 const appended=[],calls=[];
 const document={body:{append:frame=>appended.push(frame)},createElement(){return {style:{},contentWindow:{referenceCommand:state=>calls.push(state)}};}};
 const context=vm.createContext({document,Map});context.window=context;context.referenceTemplate='<html><head></head><body>player</body></html>';
 vm.runInContext(script,context);
 const update=i=>({index:i,visible:true,x:i*100,y:20,width:320,height:180,state:{running:true,audible:i===0,suspend:false,ready:true}});
 context.referenceUpdate([update(0),update(1),update(2),update(3)]);
 assert.equal(appended.length,4);
 const sources=appended.map(f=>f.src);
 assert.ok(sources[3].includes('index=3'));
 context.referenceUpdate([{...update(0),x:275},{...update(1),state:{running:true,audible:true,suspend:false,ready:true}}]);
 assert.equal(appended.length,4);assert.deepEqual(appended.map(f=>f.src),sources);
 assert.equal(appended[0].style.left,'275px');assert.equal(appended[0].style.opacity,'0.5');
 context.referencePause();assert.ok(appended.every(f=>f.style.opacity==='0'));assert.equal(calls.at(-1).suspend,true);
});
