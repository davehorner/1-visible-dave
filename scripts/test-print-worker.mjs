// Exercise the actual built WASM worker without a browser.
import {readFile,writeFile,mkdir} from 'node:fs/promises';
import {pathToFileURL} from 'node:url';
import {resolve} from 'node:path';
import assert from 'node:assert/strict';
import {Worker} from 'node:worker_threads';
const directory=resolve(process.argv[2] || 'inspection/scan-web');
const {default:init,run_print_job}=await import(pathToFileURL(resolve(directory,'print-worker.js')));
await init({module_or_path:await readFile(resolve(directory,'print-worker_bg.wasm'))});
const {snapshot,settings}=JSON.parse(await readFile(new URL('../web/tests/fixtures/print-cube.json',import.meta.url),'utf8'));
const encode=v=>new TextEncoder().encode(JSON.stringify(v));
const decode=v=>JSON.parse(new TextDecoder().decode(v));
const cube=decode(run_print_job(encode(snapshot),JSON.stringify(settings),false));
// The UI transfers compact binary geometry; JSON remains supported for fixtures.
const metadata=encode([snapshot.fracture_count??4,snapshot.center_mm,snapshot.seed,snapshot.clip]);
const chunks=[Buffer.from('VDP1')];
const word=value=>{const b=Buffer.alloc(4);b.writeUInt32LE(value);return b;};
chunks.push(word(metadata.length),metadata);
for(const [vertices,indices] of [snapshot.skin,snapshot.skull,snapshot.brain]) {
    chunks.push(word(vertices.length),word(indices.length));
    for(const vertex of vertices)for(const value of vertex.flat()) {const b=Buffer.alloc(4);b.writeFloatLE(value);chunks.push(b);}
    for(const index of indices)chunks.push(word(index));
}
const binary=Buffer.concat(chunks);
assert.deepEqual(decode(run_print_job(binary,JSON.stringify(settings),false)),cube);
assert.throws(()=>run_print_job(binary.subarray(0,binary.length-1),JSON.stringify(settings),false),/Truncated/);
// Exercise the actual postMessage handler, not only its exported WASM function.
const module=await WebAssembly.compile(await readFile(resolve(directory,'print-worker_bg.wasm')));
const worker=new Worker(`
    const {parentPort}=require('node:worker_threads');
    globalThis.self=globalThis;
    self.postMessage=(message,transfer)=>parentPort.postMessage(message,transfer);
    import(${JSON.stringify(pathToFileURL(resolve(directory,'print-job.js')).href)})
        .then(()=>parentPort.on('message',data=>self.onmessage({data})));
`,{eval:true});
let timer;
try {
    const reply=new Promise((resolve,reject)=>{
        timer=setTimeout(()=>reject(new Error('Worker protocol test timed out')),30000);
        worker.once('message',data=>data.error?reject(new Error(data.error)):resolve(data.result));
        worker.once('error',reject);
    });
    const input=new Uint8Array(binary).buffer;
    worker.postMessage({module,input,settings:JSON.stringify(settings),archive:false},[input]);
    assert.deepEqual(decode(new Uint8Array(await reply)),cube);
} finally {clearTimeout(timer);await worker.terminate();}
assert(cube.settings.scale<1 && cube.requested_scale===1);
assert(cube.parts.every(p=>p.fits && p.head===9));
const output=resolve('inspection/h3c-worker');await mkdir(output,{recursive:true});
for(const together of [true,false]) {
    const options={...settings,bed:[330,320,325],scale:1,skin:false,skull:false,brain:false,auto_orient:false,atlas_regions:[105,115],atlas_together:together,heads:{'atlas-105':1,'atlas-115':9}};
    const bytes=run_print_job(encode(snapshot),JSON.stringify(options),false);
    const plan=decode(bytes);
    assert.equal(plan.parts.length,together?1:2);
    assert(plan.parts.every(p=>p.fits && p.bad_edges===0));
    assert.equal(plan.parts.flatMap(p=>p.regions).length,2);
    const name=together?'together':'separate';
    await writeFile(resolve(output,`${name}.3mf`),run_print_job(bytes,'3mf:0',true));
    await writeFile(resolve(output,`${name}.zip`),run_print_job(bytes,'',true));
    console.log(`WASM ${name}: ${plan.parts.length} objects, 2 atlas regions, 3MF and ZIP exported`);
}
