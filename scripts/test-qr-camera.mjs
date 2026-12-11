import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import * as pairing from '../crates/viewer/src/qr_ui/pairing-storage.js';
const source=await readFile(new URL('../crates/viewer/src/qr_ui/web.rs',import.meta.url),'utf8');
const js=source.match(/inline_js\s*=\s*r#"([\s\S]*?)"#/)?.[1];
assert.ok(js,'Embedded QR camera source must be present');
const camera=await import('data:text/javascript;base64,'+Buffer.from(js).toString('base64'));
function setup(getUserMedia){
 const nodes=[];
 globalThis.document={body:{append(){}},createElement(tag){const node={tag,style:{},append(){},remove(){this.removed=true;},play:async()=>{},readyState:0,getContext:()=>({})};nodes.push(node);return node;}};
 Object.defineProperty(globalThis,'navigator',{configurable:true,value:{mediaDevices:{getUserMedia}}});
 globalThis.addEventListener=()=>{};
 return nodes;
}
const flush=()=>new Promise(resolve=>setImmediate(resolve));
test('cancel while permission is pending releases the eventual camera stream',async()=>{
 let allow;let stopped=0;const nodes=setup(()=>new Promise(resolve=>allow=resolve));
 const results=[];camera.startQrCamera(()=>'',value=>results.push(value));
 camera.stopQrCamera();allow({getTracks:()=>[{stop(){stopped++;}}]});await flush();
 assert.equal(stopped,1);assert.equal(nodes[0].removed,true);assert.deepEqual(results,[]);
});
test('denied camera access closes the preview and reports the failure',async()=>{
 const nodes=setup(async()=>{throw new Error('Permission denied');});const results=[];
 camera.startQrCamera(()=>'',value=>results.push(value));await flush();
 assert.equal(nodes[0].removed,true);assert.deepEqual(results,['!Permission denied']);
});

test('sharing preserves music and removes obsolete Wi-Fi fields without changing the selected view',()=>{
 globalThis.location={pathname:'/viewer/',search:'?cutaway',hash:'#music=ws%3A%2F%2Fold&wifi_password=old-password'};
 let target;globalThis.history={replaceState(_,__,url){target=url;}};
 pairing.useQrBrowserPairing('https://example.com/#music=ws%3A%2F%2F192.168.1.2%3A7448%2F%3Ftoken%3Dtest&native=tcp%2F192.168.1.2%3A7447&wifi_ssid=Nearby&wifi_security=wpa2&wifi_password=test-password');
 assert.ok(target.startsWith('/viewer/?cutaway#'));
 const fields=new URLSearchParams(target.split('#')[1]);assert.equal(fields.has('wifi_password'),false);assert.equal(fields.has('wifi_ssid'),false);assert.equal(fields.has('wifi_security'),false);assert.equal(fields.get('native'),'tcp/192.168.1.2:7447');
 pairing.useQrBrowserPairing('https://example.com/#music=ws%3A%2F%2F192.168.1.3%3A7448');
 assert.equal(new URLSearchParams(target.split('#')[1]).has('wifi_password'),false);
});
test('current-network probe reports success once and closes its socket',async()=>{
 let closed=0;globalThis.WebSocket=class {constructor(){setImmediate(()=>this.onopen());}close(){closed++;this.onclose?.();}};
 const results=[];camera.probeQrHost('ws://example.test',value=>results.push(value));await flush();
 assert.deepEqual(results,[true]);assert.equal(closed,1);
});
