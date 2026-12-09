import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import vm from 'node:vm';
const rust=await readFile(new URL('../crates/viewer/src/web_worker.rs',import.meta.url),'utf8');
const source=rust.split('inline_js = r#"')[1].split('"#)]')[0].replace(/export /g,'');
function harness(compile=async()=>({})) {
    const workers=[];
    class Worker {
        constructor(){this.terminated=false;workers.push(this);}
        postMessage(data){this.job=data;}
        terminate(){this.terminated=true;}
    }
    const timers=new Map();let timerId=0;
    const api=vm.runInNewContext(source+';({runReconstruction,cancelReconstruction})',{
        Worker,URL,AbortController,WebAssembly:{compile},document:{baseURI:'http://localhost/'},
        fetch:async()=>({ok:true,arrayBuffer:async()=>new ArrayBuffer(0)}),
        console:{info(){}},location:{search:''},URLSearchParams,matchMedia:()=>({matches:false}),
        setTimeout:f=>{timers.set(++timerId,f);return timerId;},clearTimeout:id=>timers.delete(id),
    });
    return {api,workers,timers};
}
const settle=async()=>{for(let i=0;i<12;i++)await Promise.resolve();};
test('switching terminates the running worker and leaves the next job independent',async()=>{
    const {api,workers,timers}=harness();
    const old=api.runReconstruction('All',28,false,0,'',true,false,'');
    const rejected=assert.rejects(old,/cancelled/);
    await settle();assert.equal(workers.length,1);
    api.cancelReconstruction();await rejected;
    assert.equal(workers[0].terminated,true);assert.equal(timers.size,0);
    const next=api.runReconstruction('Skin',28,false,0,'',false,false,'');
    await settle();assert.equal(workers.length,2);
    workers[1].onmessage({data:{result:'new model',workerBytes:0}});
    assert.equal(await next,'new model');assert.equal(workers[1].terminated,true);
});
test('cancelled jobs waiting for WASM compilation never create a worker',async()=>{
    let release;const compilation=new Promise(resolve=>{release=resolve;});
    const {api,workers}=harness(()=>compilation);
    const old=api.runReconstruction('All',28,false,0,'',true,false,'');
    const rejected=assert.rejects(old,/cancelled/);
    api.cancelReconstruction();release({});await rejected;
    assert.equal(workers.length,0);
});
test('switching also releases an idle preparation worker',async()=>{
    const {api,workers}=harness();
    const prepared=api.runReconstruction('Skin',28,false,0,'',false,true,'');
    await settle();workers[0].onmessage({data:{result:'cached',workerBytes:0}});
    await prepared;assert.equal(workers[0].terminated,false);
    api.cancelReconstruction();assert.equal(workers[0].terminated,true);
});
