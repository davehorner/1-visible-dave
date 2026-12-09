import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
const source=await readFile(new URL('./cinema-demo/timeline.js',import.meta.url),'utf8');
const {sequence}=await import('data:text/javascript;base64,'+Buffer.from(source).toString('base64'));
function models(ratio) {
    const poses=[];
    const api=new Proxy({}, {get:(_,name)=>name==='aspect'?()=>ratio:name==='model'?(...args)=>poses.push(args):()=>{}});
    sequence(api);return poses;
}
test('portrait explosion stacks skin and skull vertically and reassembles all layers',()=>{
    const poses=models(0.5);
    assert.ok(poses.some(([name,,y])=>name==='skin' && y>100));
    assert.ok(poses.some(([name,,y])=>name==='skull' && y< -100));
    for(const name of ['skin','skull','brain']) {
        const last=poses.filter(p=>p[0]===name).at(-1);
        assert.deepEqual(last.slice(1,7),[0,0,0,0,0,0]);
        assert.equal(last[7],1);
    }
});
test('wide explosion keeps the horizontal layout',()=>{
    const poses=models(1.6);
    assert.ok(poses.some(([name,x,y])=>name==='skin' && x<0 && y===0));
    assert.ok(poses.some(([name,x,y])=>name==='skull' && x>0 && y===0));
    const entry=poses.find(p=>p[0]==='brain' && p[2]===140);
    assert.ok(entry);
});

test('assembly opens the skull before brain entry and closes it before skin',()=>{
 const poses=models(0.5);
 const lift=poses.findIndex(p=>p[0]==='brain' && p[2]===140);
 const entry=poses.findIndex((p,i)=>i>lift && p[0]==='brain' && p[2]===0);
 const close=poses.findIndex((p,i)=>i>entry && p[0]==='skull' && p[9]===0);
 const skin=poses.findIndex((p,i)=>i>close && p[0]==='skin' && p[1]===0);
 assert.ok(lift>0 && entry>lift && close>entry && skin>close);
 assert.ok(poses.some(p=>p[0]==='skull' && p[9]===1));
});
