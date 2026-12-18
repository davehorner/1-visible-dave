import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import vm from 'node:vm';
const script=readFileSync(new URL('../reference-player.html',import.meta.url),'utf8').match(/<script>([\s\S]*?)<\/script>/)[1];
function fixture(index=0,position=12){
 let now=0,seq=0;const timers=new Map(),documentEvents=new Map(),messages=[],storage=new Map([[`visible-dave-reference-position-${index?'RFglU47Mxyg':'IXRrc9gljB0'}`,String(position)]]);
 const player={time:0,volume:100,muted:false,playState:-1,events:null,getCurrentTime(){return this.time;},getDuration(){return 300;},getVolume(){return this.volume;},setVolume(v){this.volume=v;},mute(){this.muted=true;},unMute(){this.muted=false;},seekTo(t){this.time=t;},playVideo(){this.playState=1;},pauseVideo(){this.playState=2;},getPlayerState(){return this.playState;}};
 const context={URL,Math,Number,performance:{now:()=>now},location:{origin:'https://org.visibledave.brain'},localStorage:{getItem:k=>storage.get(k),setItem:(k,v)=>storage.set(k,v)},setInterval:(f,ms)=>{const id=++seq;timers.set(id,{f,ms,next:now+ms});return id;},clearInterval:id=>timers.delete(id),parent:{postMessage:m=>messages.push(m)},document:{body:{style:{}},baseURI:`https://org.visibledave.brain/reference-player.html?index=${index}`,visibilityState:'visible',head:{append(){}},createElement(){return {};},getElementById(id){return id==="picture"?this.picture:{remove(){}};},picture:{style:{}},addEventListener(name,handler){documentEvents.set(name,handler);}},YT:{Player:function(_id,config){player.events=config.events;return player;}}};
 context.window=context;context.addEventListener=()=>{};context.ipc={postMessage:s=>messages.push(JSON.parse(s))};vm.createContext(context);vm.runInContext(script,context);context.onYouTubeIframeAPIReady();player.events.onReady();
 const advance=ms=>{const end=now+ms;for(;;){const next=[...timers.entries()].filter(([,t])=>t.next<=end).sort((a,b)=>a[1].next-b[1].next)[0];if(!next)break;now=next[1].next;next[1].next+=next[1].ms;next[1].f();}now=end;};
 return {context,player,messages,storage,advance,documentEvents,key:`visible-dave-reference-position-${index?'RFglU47Mxyg':'IXRrc9gljB0'}`};
}
test('audible turns resume main progress while muted previews never overwrite it',()=>{
 const f=fixture();f.context.referenceCommand({running:true,audible:true,suspend:false});assert.equal(f.player.time,12);f.advance(900);assert.equal(f.player.volume,100);assert.equal(f.player.muted,false);
 f.player.time=47;f.context.referenceCommand({running:true,audible:false,suspend:false});f.advance(900);assert.equal(f.storage.get(f.key),'47');assert.equal(f.player.muted,true);assert.equal(f.player.playState,1);
 f.player.time=201;f.advance(12000);assert.equal(f.storage.get(f.key),'47');
 f.context.referenceCommand({running:true,audible:true,suspend:false});assert.equal(f.player.time,47);f.advance(900);assert.equal(f.player.volume,100);assert.equal(f.player.muted,false);
});
test('hidden players pause and mute immediately',()=>{const f=fixture(1);f.context.referenceCommand({running:true,audible:true,suspend:false});f.advance(900);f.player.time=73;f.context.referenceCommand({running:false,audible:false,suspend:true});assert.equal(f.player.playState,2);assert.equal(f.player.muted,true);f.advance(20000);assert.equal(f.player.playState,2);assert.equal(f.storage.get(f.key),'73');});
test('player clicks start the shared mixer and failures are cleared when playback works',()=>{const f=fixture(1,38);f.player.events.onStateChange({data:1});assert.equal(f.player.time,38);assert.ok(f.messages.some(m=>m.type==='scan-reference-start'&&m.index===1));f.player.events.onError({data:150});assert.equal(f.messages.at(-1).status,1150);f.player.events.onStateChange({data:1});assert.equal(f.messages.at(-1).status,1);});

test('concealing the active player preserves playback, volume and position',()=>{
 const f=fixture();
 f.context.referenceCommand({running:true,audible:true,suspend:false,ready:true});f.advance(900);
 f.player.time=81;
 f.context.referenceCommand({running:true,audible:true,suspend:false,ready:false});
 f.context.document.hidden=true;f.documentEvents.get('visibilitychange')();
 f.advance(1000);
 assert.equal(f.player.playState,1);assert.equal(f.player.muted,false);assert.equal(f.player.volume,100);assert.equal(f.player.time,81);
 f.context.referenceCommand({running:false,audible:false,suspend:true});
 assert.equal(f.player.playState,2);assert.equal(f.player.muted,true);
});

test('wall perspective updates during playback and resets on return to DICOM',()=>{
 const f=fixture();
 const matrix=[1,0,0,0.002,0,1,0,0.001,0,0,1,0,100,50,0,1];
 f.context.referenceCommand({running:true,audible:true,suspend:false,picture:matrix,active:true});f.advance(900);
 assert.match(f.context.document.picture.style.cssText,/matrix3d\(1,0,0,0.002/);
 assert.match(f.context.document.picture.style.cssText,/#ff3030/);
 f.player.time=90;
 f.context.referenceCommand({running:true,audible:true,suspend:false,picture:matrix.map(v=>v*2)});
 assert.match(f.context.document.picture.style.cssText,/matrix3d\(2,0,0,0.004/);
 assert.match(f.context.document.picture.style.cssText,/#88939b/);
 assert.equal(f.player.time,90);assert.equal(f.player.playState,1);
 f.context.referenceCommand({running:true,audible:true,suspend:false});
 assert.equal(f.context.document.picture.style.cssText,'');
 assert.equal(f.player.time,90);
});

test('wall mirrors follow the matching source timeline without duplicating audio',()=>{
 const f=fixture(2);
 const key='visible-dave-reference-sync-IXRrc9gljB0';
 f.storage.set(key,JSON.stringify({time:74,running:true,stamp:Date.now()}));
 f.context.referenceCommand({running:true,audible:false,suspend:false});
 assert.ok(Math.abs(f.player.time-74)<0.2);
 assert.equal(f.player.muted,true);assert.equal(f.player.volume,0);assert.equal(f.player.playState,1);
 f.storage.set(key,JSON.stringify({time:151,running:true,stamp:Date.now()}));f.advance(300);
 assert.ok(Math.abs(f.player.time-151)<0.2);
 f.storage.set(key,JSON.stringify({time:151,running:false,stamp:Date.now()}));f.advance(300);
 assert.equal(f.player.playState,2);
 assert.equal(f.messages.filter(m=>m.type==='scan-reference-start').length,0);
});

test('foreground depth mask clips pictures without changing playback',()=>{
 const f=fixture(2);
 f.context.referenceCommand({running:true,audible:false,suspend:false,occlusion:{svg:"<svg/>",rect:[10,20,640,360]}});
 assert.equal(f.context.document.body.style.maskMode,'luminance');
 assert.equal(f.context.document.body.style.maskPosition,'10px 20px');
 assert.equal(f.context.document.body.style.maskSize,'640px 360px');
 assert.match(f.context.document.body.style.maskImage,/data:image\/svg\+xml/);
 f.context.referenceCommand({running:false,audible:false,suspend:true});
 assert.equal(f.context.document.body.style.maskImage,'none');
});
