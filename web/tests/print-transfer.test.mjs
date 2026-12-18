import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import vm from 'node:vm';
const source=readFileSync(new URL('../../crates/viewer/src/scan/print_web.rs',import.meta.url),'utf8');
const script=source.match(/inline_js = r#"([\s\S]*?)"#/)[1].replace(/export /g,'').replaceAll('import.meta.url',JSON.stringify('https://example.test/builds/version-123/snippets/viewer/inline7.js'));
function fixture() {
  const workers=[], fetched=[];
  class Worker {
    constructor(url){this.url=String(url);workers.push(this);}
    terminate(){this.stopped=true;}
    postMessage(message,transfer){this.message=message;this.transfer=transfer;}
  }
  const context=vm.createContext({URL,Uint8Array,Error,Worker,setTimeout,clearTimeout,document:{baseURI:'https://example.test/'},fetch:url=>{fetched.push(String(url));return {};},WebAssembly:{compileStreaming:async()=>({})}});
  vm.runInContext(script,context);
  return {context,workers,fetched};
}
test('print input transfers its original buffer and releases completed workers',async()=>{
  const {context,workers,fetched}=fixture(), input=new Uint8Array([1,2,3]);
  const pending=context.runPrint(input,'{}',false);
  await new Promise(setImmediate);
  assert.equal(workers[0].message.input,input.buffer);
  assert.equal(workers[0].transfer[0],input.buffer);
  assert.equal(workers[0].url,'https://example.test/builds/version-123/print-job.js');
  assert.deepEqual(fetched,['https://example.test/builds/version-123/print-worker_bg.wasm']);
  workers[0].onmessage({data:{result:new Uint8Array([4,5]).buffer}});
  assert.deepEqual([...await pending],[4,5]);
  assert(workers[0].stopped);
});
test('a sliced input transfers only the geometry bytes',async()=>{
  const {context,workers}=fixture();
  const input=new Uint8Array([0,86,68,80,49,0]).subarray(1,5);
  const pending=context.runPrint(input,'{}',false);
  await new Promise(setImmediate);
  assert.deepEqual([...new Uint8Array(workers[0].message.input)],[86,68,80,49]);
  workers[0].onmessage({data:{result:new Uint8Array([1]).buffer}});
  await pending;
});
test('new requests terminate prior work and closing cancels the current request',async()=>{
  const {context,workers}=fixture();
  const first=context.runPrint(new Uint8Array(8),'{}',false);
  const cancelled=assert.rejects(first,/cancelled/);
  await new Promise(setImmediate);
  const second=context.runPrint(new Uint8Array(8),'{}',false);
  const closed=assert.rejects(second,/cancelled/);
  await new Promise(setImmediate);
  assert(workers[0].stopped);
  context.cancelPrint();
  await Promise.all([cancelled,closed]);
  assert(workers[1].stopped);
});
