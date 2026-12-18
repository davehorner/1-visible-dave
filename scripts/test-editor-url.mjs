import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
const source=await readFile(new URL('../crates/viewer/src/web_recovery.rs',import.meta.url),'utf8');
const body=source.slice(source.indexOf('export function setViewerView(mode) {')+'export function setViewerView(mode) {'.length,source.indexOf('\n}',source.indexOf('export function setViewerView(mode) {')));

test('Scan navigation sets a reloadable scan URL and removes it when leaving',()=>{
  const location={href:'https://example.test/?PD=phone'};
  const history={state:null,replaceState(_,__,url){location.href=url.toString();}};
  const navigate=new Function('mode','location','history',body);
  navigate('scan',location,history);
  assert.equal(new URL(location.href).search,'?scan');
  location.href+='&quality=fast#music=pairing';
  navigate('scan',location,history);
  assert.equal(new URL(location.href).search,'?quality=fast&scan');
  navigate('scene',location,history);
  assert.equal(new URL(location.href).search,'?quality=fast&scene=');
  assert.equal(new URL(location.href).hash,'#music=pairing');
});
test('editor/app round trip replaces the workspace flag and preserves connection data',()=>{
  const location={href:'https://example.test/?EDITOR=phone&quality=fast#music=pairing'};
  const history={state:{existing:true},replaceState(state,_,url){assert.equal(state,this.state);location.href=url.toString();}};
  const navigate=new Function('mode','location','history',body);
  navigate('demo',location,history);
  assert.equal(new URL(location.href).search,'?quality=fast&demo=');
  navigate('editor',location,history);
  assert.equal(new URL(location.href).search,'?quality=fast&editor=');
  assert.equal(new URL(location.href).hash,'#music=pairing');
});

test('tour/app round trip replaces tour flags without losing connection data',()=>{
  const location={href:'https://example.test/?TOUR=framed&quality=fast#music=pairing'};
  const history={state:null,replaceState(_,__,url){location.href=url.toString();}};
  const navigate=new Function('mode','location','history',body);
  navigate('scene',location,history);
  assert.equal(new URL(location.href).search,'?quality=fast&scene=');
  navigate('tour',location,history);
  assert.equal(new URL(location.href).search,'?quality=fast&tour=');
  assert.equal(new URL(location.href).hash,'#music=pairing');
});
