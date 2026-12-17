// Exercise the actual built WASM worker without a browser.
import {readFile,writeFile,mkdir} from 'node:fs/promises';
import {pathToFileURL} from 'node:url';
import {resolve} from 'node:path';
import assert from 'node:assert/strict';
const directory=resolve(process.argv[2] || 'inspection/scan-web');
const {default:init,run_print_job}=await import(pathToFileURL(resolve(directory,'print-worker.js')));
await init({module_or_path:await readFile(resolve(directory,'print-worker_bg.wasm'))});
const {snapshot,settings}=JSON.parse(await readFile(new URL('../web/tests/fixtures/print-cube.json',import.meta.url),'utf8'));
const encode=v=>new TextEncoder().encode(JSON.stringify(v));
const decode=v=>JSON.parse(new TextDecoder().decode(v));
const cube=decode(run_print_job(encode(snapshot),JSON.stringify(settings),false));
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
