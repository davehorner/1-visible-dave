import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';

// Exercise the production browser/Android adapter, including the exact named
// wrapper emitted by the Rust storyboard generator.
const adapter=await readFile(new URL('../crates/viewer/src/web_cinema.rs',import.meta.url),'utf8');
const prefix=adapter.slice(adapter.indexOf('    const cues = []'),adapter.indexOf('    if (source ==='));
const compile=new Function('sequence','window',prefix+'sequence(api);return cues;');

test('named sections and separate movement/appearance survive script compilation',()=>{
    const shots=[{name:'Front',view:'cutaway',duration:0,hold:8,movement:{yaw:1,quarter:'left-front',motion:'orbit',strength:0.55},appearance:{surface:'both',atlas:true}},
        {name:'MRI',view:'dicom',duration:3,hold:2,movement:{yaw:2,slices:[0.2,-0.1]},appearance:{surface:'Dicom',atlas:false}}];
    const cues=compile(({frame,caption})=>{
        const keyframe=options=>frame(JSON.stringify(options));
        const section=({name},body)=>{caption(name);body();};
        section({name:'Opening'},()=>keyframe(shots[0]));
        section({name:'MRI study'},()=>keyframe(shots[1]));
    },{innerWidth:1200,innerHeight:800});
    assert.deepEqual(cues,[{Caption:'Opening'},{Frame:shots[0]},{Caption:'MRI study'},{Frame:shots[1]}]);
});
test('malformed keyframe JSON is reported rather than silently omitted',()=>{
    assert.throws(()=>compile(({frame})=>frame('{bad'),{innerWidth:1200,innerHeight:800}),SyntaxError);
});
