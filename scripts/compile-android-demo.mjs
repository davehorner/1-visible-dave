// Bake the shared JavaScript timeline into validated Rust cues for the native APK.
// Reuse the browser adapter so parameter defaults and coordinate mapping stay identical.
import {readFile,writeFile,mkdir} from 'node:fs/promises';
const root=new URL('../',import.meta.url);
const source=await readFile(new URL('scripts/cinema-demo/timeline.js',root),'utf8');
const {sequence}=await import('data:text/javascript;base64,'+Buffer.from(source).toString('base64'));
const adapter=await readFile(new URL('crates/viewer/src/web_cinema.rs',root),'utf8');
const prefix=adapter.slice(adapter.indexOf('    const cues = []'),adapter.indexOf('    if (source ==='));
if(!prefix.includes('const api ='))throw new Error('Cannot locate shared cinema adapter');
const compile=new Function('sequence','window',prefix+'sequence(api);return cues;');
await mkdir(new URL('scripts/cinema-demo/android/',root),{recursive:true});
for(const [name,width,height] of [['portrait',720,1600],['wide',1600,900]]) {
 const cues=compile(sequence,{innerWidth:width,innerHeight:height});
 const output=new URL(`scripts/cinema-demo/android/${name}.json`,root),json=JSON.stringify(cues);
 let previous;try{previous=await readFile(output,'utf8');}catch{}
 if(previous!==json)await writeFile(output,json);
 console.log(`Android ${name}: ${cues.length} cues`);
}
