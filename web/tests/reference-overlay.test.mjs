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
