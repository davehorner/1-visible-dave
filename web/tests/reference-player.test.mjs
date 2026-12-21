import test from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import vm from 'node:vm';
const script=readFileSync(new URL('../reference-player.html',import.meta.url),'utf8').match(/<script>([\s\S]*?)<\/script>/)[1];
function fixture(index=0,position=12){
 let now=0,seq=0;const timers=new Map(),documentEvents=new Map(),messages=[],storage=new Map([[`visible-dave-reference-position-${index?'RFglU47Mxyg':'IXRrc9gljB0'}`,String(position)]]);
 const player={time:0,volume:100,muted:false,playState:-1,events:null,getCurrentTime(){return this.time;},getDuration(){return 300;},getVolume(){return this.volume;},setVolume(v){this.volume=v;},mute(){this.muted=true;},unMute(){this.muted=false;},seekTo(t){this.time=t;},playVideo(){this.playState=1;},pauseVideo(){this.playState=2;},getPlayerState(){return this.playState;}};
 const context={URL,Math,Number,performance:{now:()=>now},location:{origin:'https://org.visibledave.brain'},localStorage:{getItem:k=>storage.get(k),setItem:(k,v)=>storage.set(k,v)},setInterval:(f,ms)=>{const id=++seq;timers.set(id,{f,ms,next:now+ms});return id;},clearInterval:id=>timers.delete(id),parent:{postMessage:m=>messages.push(m)},document:{body:{style:{}},baseURI:`https://org.visibledave.brain/reference-player.html?index=${index}`,visibilityState:'visible',head:{append(){}},createElement(){return {};},getElementById(id){return id==="picture"?this.picture:id==="composition"?this.body:id==="wall-occlusion"||id==="wall-visible"?this.mask:{remove(){}};},picture:{style:{}},mask:{attributes:{},setAttribute(k,v){this.attributes[k]=v;}},addEventListener(name,handler){documentEvents.set(name,handler);}},YT:{Player:function(_id,config){player.events=config.events;return player;}}};
 context.window=context;context.addEventListener=()=>{};context.ipc={postMessage:s=>messages.push(JSON.parse(s))};vm.createContext(context);vm.runInContext(script,context);context.onYouTubeIframeAPIReady();player.events.onReady();
 const advance=ms=>{const end=now+ms;for(;;){const next=[...timers.entries()].filter(([,t])=>t.next<=end).sort((a,b)=>a[1].next-b[1].next)[0];if(!next)break;now=next[1].next;next[1].next+=next[1].ms;next[1].f();}now=end;};
 return {context,player,messages,storage,advance,documentEvents,key:`visible-dave-reference-position-${index?'RFglU47Mxyg':'IXRrc9gljB0'}`};
}
function androidFollower(){
 const f=fixture(1);
 f.context.ReferenceBridge={};
 const retries=[],reloads=[];
 f.player.playVideo=()=>retries.push(true);
 f.player.loadVideoById=(id,t)=>reloads.push([id,t]);
 const send=(sessionTime,running=true)=>f.context.referenceCommand({sessionTime,running,audible:true,suspend:false});
 send(10);retries.length=0;
 return {...f,send,retries,reloads};
}
test('Android retries a stalled follower and bounds reloads at the latest host time',()=>{
 const f=androidFollower();f.player.playState=3;
 for(let i=0;i<=9;i++){f.send(10+i);f.advance(1000);}
 assert.equal(f.retries.length,1);
 assert.deepEqual(f.reloads,[['RFglU47Mxyg',18]]);
 assert.equal(f.player.time,10);
 f.advance(9000);f.send(29);
 assert.equal(f.reloads.length,1);
});
test('Android lets a recovered player run before correcting and respects host pause',()=>{
 const f=androidFollower();f.player.playState=3;
 f.send(11);f.advance(3000);f.player.playState=1;f.send(14);
 assert.equal(f.player.time,10);
 f.advance(600);f.send(14.6);assert.equal(f.player.time,15);
 f.send(19,false);assert.equal(f.player.time,19);
 f.player.events.onStateChange({data:1});assert.equal(f.player.playState,2);
 f.advance(10000);f.send(19,false);
 assert.equal(f.retries.length,0);assert.equal(f.reloads.length,0);
});
test('Android follows a host track jump during buffering and shares wall decoders',()=>{
 const f=androidFollower();
 let shared=false;f.context.parent.referenceBuffering=()=>{shared=true;};
 f.player.playState=3;f.send(11);f.advance(1300);f.send(98);
 assert.equal(f.player.time,98);assert.equal(shared,true);
 const html=readFileSync(new URL('../../android/app/src/main/assets/reference-host.html',import.meta.url),'utf8');
 const host={window:{}};
 vm.runInNewContext(html.match(/<script>([\s\S]*?)<\/script>/)[1],host);
 const source={index:0,visible:true,state:{running:true,ready:false,audible:true,sessionTime:98}};
 const wall={index:2,visible:true,state:{running:true,ready:true,picture:[1,2,3],audible:false}};
 const updates=[source,wall];
 assert.equal(host.playbackSurfaces(updates),updates);
 host.window.referenceBuffering();
 const [projected,duplicate]=host.playbackSurfaces(updates);
 assert.equal(projected.state.picture,wall.state.picture);
 assert.equal(projected.state.audible,true);assert.equal(projected.state.sessionTime,98);
 assert.equal(duplicate.visible,false);
 source.state.ready=true;
 assert.equal(host.playbackSurfaces(updates)[0],source);
});
test('Android converges without seeking and resets speed on pause or clock loss',()=>{
 const f=androidFollower(),rates=[];
 f.player.playState=1;
 f.player.getAvailablePlaybackRates=()=>[0.75,1,1.25];
 f.player.setPlaybackRate=v=>rates.push(v);
 f.send(11);f.send(11.1);assert.equal(f.player.time,10);
 f.player.time=11.1;f.send(11.15);
 f.send(10.5);f.send(undefined);
 assert.deepEqual(rates,[1.25,1,0.75,1]);
 f.send(12);f.send(13);f.send(13,false);
 assert.equal(rates.at(-1),1);
});
test('queued native commands advance only running positions and expire on the original deadline',()=>{
 const f=fixture();
 f.context.Date={now:()=>12000};
 f.context.ReferenceBridge={};
 const send=(sessionStamp,running=true)=>f.context.referenceCommand({sessionStamp,sessionTime:25,running,audible:true});
 send(11920);
 assert.equal(f.player.time,25.08);
 f.advance(1920);
 assert.equal(vm.runInContext('anchor',f.context),null);
 f.player.time=10;send(9900);
 assert.equal(f.player.time,10);
 send(11920,false);
 assert.equal(f.player.time,25);
});
test('two followers steer in opposite directions from the same host timeline',()=>{
 const host=fixture(),early=androidFollower(),late=androidFollower();
 const rates=[[],[],[]];
 for(const [i,f] of [host,early,late].entries()){
  f.player.playState=1;
  f.player.getAvailablePlaybackRates=()=>[.75,1,1.25];
  f.player.setPlaybackRate=r=>rates[i].push(r);
 }
 for(let i=0;i<8;i++){
  const cursor=10+i*.08;
  for(const f of [host,early,late])f.player.time=cursor;
  host.context.referenceCommand({running:true,audible:true});
  early.send(cursor-.060);late.send(cursor+.060);
  for(const f of [host,early,late]){
   f.player.time+=.08;
   f.advance(80);
  }
 }
 assert.deepEqual(rates[0],[]);
 assert.equal(rates[1][0],.75);
 assert.equal(rates[2][0],1.25);
});
test('persistent small errors survive one noisy tick and produce a bounded rate pulse',()=>{
 for(const sign of [-1,1]){
  const f=androidFollower(),rates=[];
  f.player.playState=1;
  f.player.getAvailablePlaybackRates=()=>[.75,1,1.25];
  f.player.setPlaybackRate=r=>rates.push(r);
  f.send(10+.05*sign);
  for(let i=1;i<=5;i++){f.player.time=10+i*.08+(i===3?.07*sign:0);f.advance(80);}
  assert.deepEqual(rates,[1+.25*sign]);
  for(let i=6;i<=13;i++){f.player.time=10+i*.08;f.advance(80);}
  assert.deepEqual(rates,[1+.25*sign,1]);
 }
});
test('steady playback corrects sub-180 ms drift between snapshots and releases on expiry',()=>{
 const f=androidFollower(),rates=[];
 f.player.playState=1;
 f.player.getAvailablePlaybackRates=()=>[.75,1,1.25];
 f.player.setPlaybackRate=r=>rates.push(r);
 f.player.time=10;
 f.send(10.12);
 assert.deepEqual(rates,[]);
 for(let i=1;i<=5;i++){f.player.time=10+i*.08;f.advance(80);}
 assert.deepEqual(rates,[1.25]);
 f.player.time=10.57;f.advance(80);
 assert.deepEqual(rates,[1.25,1]);
 f.player.time=10.80;f.advance(80);
 assert.equal(rates.at(-1),1);
 f.player.time=11.20;f.advance(80);
 assert.equal(rates.at(-1),.75);
 f.advance(1360);
 assert.equal(rates.at(-1),1);
 assert.equal(f.player.time,11.20);
});
test('shared start prebuffers the alternate once and keeps its cursor through resume and first switch',()=>{
 const f=fixture(1,38),seeks=[];
 f.player.seekTo=t=>{seeks.push(t);f.player.time=t;};
 const send=opts=>f.context.referenceCommand({running:true,audible:false,suspend:false,...opts});
 send({prime:true});
 assert.equal(f.player.playState,1);
 assert.equal(f.player.muted,true);
 assert.equal(f.player.volume,0);
 f.player.time=40;send({prime:true});
 send({fadeMs:0});f.advance(4000);send({});
 f.player.time=58;send({running:false});
 assert.equal(f.player.playState,2);
 send({prime:true});send({fadeMs:0});f.advance(4000);send({});
 assert.equal(f.player.time,58);
 assert.equal(f.player.playState,1);
 assert.ok(!f.messages.some(m=>m.type==='scan-reference-audio-ready'));
 f.player.time=76;send({prepare:true});f.advance(80);
 assert.deepEqual(seeks,[38]);
 assert.equal(f.player.muted,true);
 assert.equal(f.messages.filter(m=>m.type==='scan-reference-audio-ready').length,1);
 send({audible:true,fadeMs:0});f.advance(4000);
 assert.equal(f.player.volume,100);
 assert.equal(f.player.time,76);
});
test('ended muted alternate loops without overwriting progress or restarting after pause',()=>{
 const f=fixture(1,38);
 const send=opts=>f.context.referenceCommand({running:true,audible:false,suspend:false,...opts});
 send({prime:true});send({fadeMs:0});send({});
 f.player.time=300;f.player.playState=0;f.player.events.onStateChange({data:0});
 assert.equal(f.player.time,0);
 assert.equal(f.player.playState,1);
 assert.equal(f.player.muted,true);
 assert.equal(f.storage.get(f.key),'38');
 f.player.time=9;send({prepare:true});f.advance(80);
 assert.equal(f.player.time,9);
 assert.ok(f.messages.some(m=>m.type==='scan-reference-audio-ready'));
 send({running:false});f.player.events.onStateChange({data:0});
 assert.equal(f.player.playState,2);
});
test('return near the end waits for decoded frames from the new loop',()=>{
 const f=fixture();
 const send=opts=>f.context.referenceCommand({running:true,audible:false,...opts});
 send({audible:true});f.advance(900);f.player.time=273;
 send({fadeMs:0});f.advance(4200);send({});
 f.player.time=298;
 const seeks=[];f.player.seekTo=t=>seeks.push(t);
 send({prepare:true});f.advance(120);
 assert.deepEqual(seeks,[0]);
 assert.ok(!f.messages.some(m=>m.type==='scan-reference-audio-ready'));
 f.player.time=.15;f.advance(80);
 assert.ok(f.messages.some(m=>m.type==='scan-reference-audio-ready'));
});
test('alternate prebuffer follows the host cursor instead of restoring local progress',()=>{
 const f=fixture(1,38);
 f.context.ReferenceBridge={};
 f.context.referenceCommand({running:true,audible:false,prime:true,sessionTime:95});
 assert.equal(f.player.time,95);
 assert.equal(f.player.muted,true);
 assert.equal(f.player.playState,1);
});
test('a shared outgoing preview stays warm for the return without rewinding local progress',()=>{
 const f=fixture();
 const send=opts=>f.context.referenceCommand({running:true,audible:false,suspend:false,...opts});
 send({audible:true});f.advance(900);f.player.time=47;
 send({fadeMs:0,fadeLeadMs:500,fadeDurationMs:2000});f.advance(2600);
 assert.equal(f.player.muted,true);
 send({});f.player.time=66;
 send({prepare:true});f.advance(100);
 assert.equal(f.player.time,66);
 assert.equal(f.storage.get(f.key),'47');
 assert.ok(f.messages.some(m=>m.type==='scan-reference-audio-ready'));
});
test('a slow track keeps its decoded frames after the shared fade expires',()=>{
 const f=androidFollower();
 const rates=[];
 f.player.getAvailablePlaybackRates=()=>[1,1.25];
 f.player.setPlaybackRate=v=>rates.push(v);
 f.player.playState=3;
 f.send(80);f.advance(3200);
 f.player.playState=1;f.send(83.2);
 f.advance(900);f.player.time=81.1;f.send(84.1);
 assert.equal(f.player.time,81.1);
 assert.deepEqual(rates,[1.25]);
 f.player.time=84.1;f.send(84.15);
 assert.deepEqual(rates,[1.25,1]);
});
test('session time overrides local progress and rate limits corrections during playback',()=>{
 const f=fixture(0,12);
 const send=(sessionTime,running=true)=>f.context.referenceCommand({sessionTime,running,audible:true,suspend:!running});
 send(72);assert.equal(f.player.time,72);
 send(77);assert.equal(f.player.time,72);
 f.advance(2100);f.player.playState=3;send(80);assert.equal(f.player.time,72);
 f.player.playState=1;send(81);assert.equal(f.player.time,81);
 send(82,false);assert.equal(f.player.time,82);assert.equal(f.player.playState,2);
 send(305);assert.equal(f.player.time,5);
});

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
 f.storage.set(key,JSON.stringify({time:151,running:true,stamp:Date.now()}));f.advance(2100);
 assert.ok(Math.abs(f.player.time-151)<0.2);
 f.storage.set(key,JSON.stringify({time:151,running:false,stamp:Date.now()}));f.advance(300);
 assert.equal(f.player.playState,2);
 assert.equal(f.messages.filter(m=>m.type==='scan-reference-start').length,0);
});

test('foreground depth mask clips pictures without changing playback',()=>{
 const f=fixture(2);
 f.context.referenceCommand({running:true,audible:false,suspend:false,occlusion:{svg:"<svg xmlns='http://www.w3.org/2000/svg'/>",rect:[10,20,640,360]}});
 assert.equal(f.context.document.mask.attributes.transform,'translate(10 20) scale(2.5 2.5)');
 assert.ok(f.context.document.mask.attributes.d.startsWith("M0 0H256V144H0Z"));

 assert.equal(f.context.document.body.style.clipPath,'url(#wall-occlusion)');
 f.context.referenceCommand({running:false,audible:false,suspend:true});
 assert.equal(f.context.document.body.style.clipPath,'none');
});

test('unchanged occlusion reuses one mask instead of allocating image URLs per frame',()=>{
 const f=fixture(2);let writes=0;
 f.context.document.mask.setAttribute=()=>{writes++;};
 const command={running:true,audible:false,suspend:false,occlusion:{svg:"<svg xmlns='http://www.w3.org/2000/svg'/>",rect:[0,0,640,360]}};
 for(let i=0;i<120;i++)f.context.referenceCommand(command);
 assert.equal(writes,2);
 assert.equal(f.context.document.body.style.clipPath,'url(#wall-occlusion)');
 assert.ok(!script.includes('data:image/svg+xml'));
});

test('shared handoff uses elapsed clock time and holds the old source through buffering',()=>{
 const out=fixture(),incoming=fixture(1);
 const run={running:true,suspend:false,sessionTime:12};
 for(const f of [out,incoming]){
  f.context.ReferenceBridge={};
  f.context.parent.referencePlaying=()=>incoming.context.referencePlaying();
  f.context.referenceCommand({...run,audible:f===out});
  f.advance(1000);
 }
 const fade=(f,fadeMs)=>f.context.referenceCommand({...run,fadeMs,fadeLeadMs:2100,fadeDurationMs:2500,audible:f===incoming});
 incoming.player.playVideo=()=>{};
 incoming.player.playState=3;
 fade(out,0);fade(incoming,0);
 out.advance(3000);incoming.advance(3000);
 assert.equal(out.player.volume,100);assert.equal(incoming.player.volume,0);
 incoming.player.playState=1;
 fade(out,3300);fade(incoming,3300);
 for(let i=1;i<=12;i++){
  incoming.player.time=12+i*.05;
  incoming.advance(50);out.advance(50);
  assert.ok(Math.abs(out.player.volume+incoming.player.volume-100)<1);
 }
 assert.ok(incoming.player.volume>55);
 out.advance(1400);incoming.advance(1400);
 assert.equal(out.player.muted,true);assert.equal(incoming.player.volume,100);
});
test('warm resume and promotion preserve buffered playback without an extra seek',()=>{
 const f=fixture(1);f.context.ReferenceBridge={};
 const send=(running,audible,sessionTime)=>f.context.referenceCommand({running,audible,sessionTime,suspend:!running});
 send(true,true,45);send(false,false,45);
 let seeks=0,starts=0;
 f.player.seekTo=()=>seeks++;
 f.player.playVideo=()=>{starts++;f.player.playState=1;};
 send(true,false,45.8);send(true,true,46);
 assert.equal(seeks,0);assert.equal(starts,1);
});
test('buffering replacement does not fade the outgoing audio and starts one crossfade when ready',()=>{
 const outgoing=fixture(0,12), incoming=fixture(1,38);
 outgoing.context.referenceCommand({running:true,audible:true,suspend:false});outgoing.advance(900);
 incoming.context.referenceCommand({running:true,audible:false,suspend:false});
 incoming.context.referenceCommand({running:true,audible:false,suspend:false,prepare:true});
 incoming.player.playState=3;incoming.advance(2000);outgoing.advance(2000);
 assert.equal(outgoing.player.volume,100);assert.equal(outgoing.player.playState,1);
 assert.equal(incoming.messages.filter(m=>m.type==='scan-reference-audio-ready').length,0);
 incoming.player.playState=1;incoming.advance(40);
 assert.equal(incoming.messages.filter(m=>m.type==='scan-reference-audio-ready').length,1);
 let seeks=0;const seek=incoming.player.seekTo;incoming.player.seekTo=function(t){seeks++;seek.call(this,t);};
 incoming.context.referenceCommand({running:true,audible:true,suspend:false,prepare:false});
 outgoing.context.referenceCommand({running:true,audible:false,suspend:false,prepare:false});
 incoming.advance(400);outgoing.advance(400);
 assert.ok(incoming.player.volume>0&&incoming.player.volume<100);
 assert.ok(outgoing.player.volume>0&&outgoing.player.volume<100);
 assert.equal(incoming.player.playState,1);assert.equal(outgoing.player.playState,1);
 assert.equal(seeks,0,'prepared player must not seek or restart at the handoff');
 incoming.advance(500);outgoing.advance(500);
 assert.equal(incoming.player.volume,100);assert.equal(outgoing.player.volume,0);assert.equal(outgoing.player.muted,true);
 for(let i=0;i<20;i++)incoming.context.referenceCommand({running:true,audible:true,suspend:false});
 assert.equal(seeks,0,'repeated presentation updates must not reload audio');
});

test('stopping while an incoming player is buffering cancels the pending handoff',()=>{
 const f=fixture(1,38);
 f.context.referenceCommand({running:true,audible:false,suspend:false,prepare:true});f.player.playState=3;
 f.context.referenceCommand({running:false,audible:false,suspend:true});f.advance(2000);
 assert.equal(f.player.playState,2);assert.equal(f.player.volume,0);
 assert.equal(f.messages.filter(m=>m.type==='scan-reference-audio-ready').length,0);
});

test('buffering wall mirror is not repeatedly sought or restarted by presentation frames',()=>{
 const f=fixture(2);let seeks=0,starts=0;
 f.player.seekTo=function(t){seeks++;this.time=t;};
 f.player.playVideo=function(){starts++;this.playState=3;};
 f.storage.set('visible-dave-reference-sync-IXRrc9gljB0',JSON.stringify({time:74,running:true,stamp:Date.now()}));
 f.context.referenceCommand({running:true,audible:false,suspend:false});
 for(let i=0;i<120;i++)f.context.referenceCommand({running:true,audible:false,suspend:false});
 f.advance(5000);
 assert.equal(seeks,1);assert.equal(starts,1);
});

test('muted source runs continuously without periodic random seeks',()=>{
 const f=fixture(1);let seeks=0;
 f.player.seekTo=function(t){seeks++;this.time=t;};
 f.context.referenceCommand({running:true,audible:false,suspend:false});
 f.advance(60000);
 assert.equal(seeks,0);assert.equal(f.player.playState,1);assert.equal(f.player.muted,true);
});

test('Play stays muted through repeated readiness requests until shared fade',()=>{
 const f=fixture();
 const start={running:true,audible:true,suspend:false,prime:true};
 f.context.referenceCommand(start);
 assert.equal(f.player.time,12);
 f.player.time=13;
 f.context.referenceCommand(start);f.advance(1000);
 assert.equal(f.player.time,13);assert.equal(f.player.playState,1);
 assert.equal(f.player.muted,true);assert.equal(f.player.volume,0);
 f.context.referenceCommand({...start,prime:false,fadeMs:0,fadeLeadMs:800,fadeDurationMs:2000});
 f.advance(700);assert.equal(f.player.volume,0);
 f.advance(1200);assert.equal(f.player.muted,false);assert.ok(f.player.volume>40&&f.player.volume<65);
 f.advance(1200);assert.equal(f.player.volume,100);
});

test('cancelling a negotiated start leaves no pending fade',()=>{
 const f=fixture();
 f.context.referenceCommand({running:true,audible:true,suspend:false,prime:true});
 f.context.referenceCommand({running:false,audible:true,suspend:false});
 f.advance(6000);
 assert.equal(f.player.playState,2);assert.equal(f.player.muted,true);assert.equal(f.player.volume,0);
});

test('Android uses fast catch-up only in silent pre-roll and releases near target',()=>{
 const f=androidFollower(),rates=[];
 f.player.playState=1;
 f.player.getAvailablePlaybackRates=()=>[1,1.25,2];
 f.player.setPlaybackRate=v=>rates.push(v);
 const send=(sessionTime,prime)=>f.context.referenceCommand({running:true,audible:true,prime,sessionTime});
 send(11,true);send(11.1,true);
 send(11.2,false);
 f.player.time=11.25;send(11.3,false);
 assert.deepEqual(rates,[2,1.25,1]);
});

test('one acoustic train per ID even with repeated snapshots',async()=>{
 const f=fixture(),starts=[];
 f.context.setTimeout=fn=>fn();
 f.context.AudioContext=class {
  sampleRate=48000;currentTime=3;state='running';
  resume(){}
  createBuffer(_,n){return {getChannelData:()=>new Float32Array(n)};}
  createBufferSource(){return {connect(){},start:t=>starts.push(t)};}
 };
 const send=(id,delay)=>f.context.referenceCommand({running:false,chirp:[id,Date.now()+delay,true]});
 send(1,1500);send(1,1400);send(2,-100);
 await new Promise(resolve=>setImmediate(resolve));
 assert.equal(starts.length,7);
 assert.ok(Math.abs(starts[6]-starts[0]-2.28)<1e-6);
});

test('silent correction adapts to the remaining lead, slows an early player and releases near sync',()=>{
 const f=androidFollower(),rates=[];
 f.player.playState=1;
 f.player.getAvailablePlaybackRates=()=>[.5,.75,1,1.25,1.5,2];
 f.player.setPlaybackRate=r=>rates.push(r);
 const send=(time,phase)=>f.context.referenceCommand({running:true,audible:true,
  sessionTime:time,fadeMs:phase,fadeLeadMs:1800,fadeDurationMs:2400});
 send(10.48,0);
 send(10.48,1600);
 send(10.02,1650);
 send(9.55,1700);
 send(9.99,1750);
 assert.deepEqual(rates,[1.25,2,1,.5,1]);
});

test('incoming follower holds through drift then releases the old source when aligned',()=>{
 const out=fixture(),f=fixture(1);
 for(const p of [out,f]){
  p.context.ReferenceBridge={};
  p.player.isMuted=()=>p.player.muted;
  p.player.getAvailablePlaybackRates=()=>[.5,.75,1,1.25,1.5,2];
  p.player.setPlaybackRate=r=>p.player.rate=r;
  p.context.referenceCommand({audible:p===out,sessionTime:12,running:true});
  p.advance(1000);
 }
 out.context.parent.referencePlaying=()=>f.context.referencePlaying();
 const send=(p,phase,t)=>p.context.referenceCommand({running:true,audible:p===f,sessionTime:t,
  fadeMs:phase,fadeLeadMs:800,fadeDurationMs:2000});
 send(f,1100,13);send(out,1100,12);
 f.advance(200);out.advance(200);
 assert.equal(f.player.volume,0);assert.equal(out.player.volume,100);
 assert.equal(f.player.rate,2);
 f.player.time=13.2;
 send(f,1300,13.2);send(out,1300,12.2);
 for(let i=1;i<=5;i++){
  f.player.time=13.2+i*.05;
  f.advance(50);out.advance(50);
  if(i<4)assert.equal(f.player.muted,true);
 }
 assert.ok(f.player.volume>0);assert.equal(out.player.volume+f.player.volume,100);
 assert.ok(f.player.rate<=1.25);
});

test('neither the fade deadline nor a stale clock can release the incoming player',()=>{
 const f=androidFollower();
 f.player.playState=1;
 const run={running:true,following:true,audible:true,mixTurn:12};
 f.context.referenceCommand({...run,sessionTime:11,fadeMs:800,fadeLeadMs:800,fadeDurationMs:2000});
 f.advance(3200);
 assert.equal(f.player.volume,0);
 assert.equal(f.player.muted,true);
 assert.equal(f.context.referencePlaying(),false);
 // No more fade metadata. A fresh sample alone is insufficient.
 f.context.referenceCommand({...run,sessionTime:14.2});
 f.advance(500);
 assert.equal(f.player.volume,0);
 for(let i=0;i<=6;i++){
  f.player.time=14.7+i*.05;
  f.context.referenceCommand({...run,sessionTime:f.player.time});
  f.player.time+=.05;f.advance(50);
 }
 assert.equal(f.player.muted,false);
 assert.ok(f.player.volume>0);
});

test('late follower with no clock stays muted, including a wall-only owner',()=>{
 for(const [index,mode] of [[0,{mixTurn:3}],[3,{turn:4,owner:true}]]){
  const f=fixture(index);
  const run={...mode,following:true,running:true,audible:true};
  f.context.referenceCommand(run);f.advance(3000);
  assert.equal(f.player.muted,true);
  assert.equal(f.player.volume,0);
  for(let i=0;i<7;i++){
   f.player.time=15+i*.05;
   f.context.referenceCommand({...run,sessionTime:f.player.time});
   f.player.time+=.05;f.advance(50);
  }
  assert.equal(f.player.muted,false);
  assert.ok(f.player.volume>0);
 }
});

test('local preparation feedback tracks the projected clock and expires without snapshots',()=>{
 const f=androidFollower(),rates=[];
 f.player.playState=1;
 f.player.getAvailablePlaybackRates=()=>[.5,.75,1,1.25,2];
 f.player.setPlaybackRate=r=>rates.push(r);
 f.context.referenceCommand({running:true,audible:true,prime:true,sessionTime:11});
 assert.equal(rates.at(-1),2);
 f.player.time=11.08;f.advance(80);assert.equal(rates.at(-1),1);
 f.advance(1000);assert.equal(rates.at(-1),2);
 f.advance(1000);assert.equal(rates.at(-1),1);
 assert.equal(f.player.volume,0);
});

test('nearby positions across a loop boundary do not cause a seek',()=>{
 const f=androidFollower();
 f.player.time=299.96;f.player.playState=1;
 f.send(.02);assert.equal(f.player.time,299.96);
});

test('queued fade advances with its cursor and waits for actual normal speed',()=>{
 const f=androidFollower();
 f.context.Date={now:()=>1100};
 f.player.playState=1;f.player.time=10.1;
 let rate=1.25;
 f.player.getPlaybackRate=()=>rate;
 const send=(time,stamp)=>f.context.referenceCommand({running:true,audible:true,sessionTime:time,
  sessionStamp:stamp,fadeMs:900,fadeLeadMs:950,fadeDurationMs:2000});
 f.advance(2100);
 send(10,1000);
 assert.equal(vm.runInContext('state.fadeMs',f.context),1000);
 assert.equal(f.player.volume,0);
 rate=1;f.player.time=10.15;f.advance(50);
 assert.equal(f.player.volume,0);
 assert.equal(f.context.referencePlaying(),false);
 f.player.time=10.05;f.advance(50);
 for(let i=3;i<=5;i++){
  f.player.time=10.1+i*.05;f.advance(50);
  assert.equal(f.player.volume,0);
 }
 f.player.time=10.4;f.advance(50);
 assert.ok(f.player.volume>0);
 assert.equal(f.context.referencePlaying(),true);
});
test('clock smoothing damps a brief timestamp jump but follows a real seek',()=>{
 const f=androidFollower();
 f.context.Date={now:()=>1000};
 f.player.playState=1;
 const send=sessionTime=>f.context.referenceCommand({running:true,audible:true,sessionStamp:1000,sessionTime});
 f.advance(80);send(10.18);
 const anchor=vm.runInContext('anchor.time',f.context);
 assert.ok(anchor>10.08&&anchor<10.12);
 send(88);assert.equal(f.player.time,88);
});
test('simulated delayed and early decoders converge through preparation and crossfade',()=>{
 for(const offset of [-1.45,.62]){
  const f=androidFollower();
  f.player.time=10+offset;f.player.playState=1;
  let rate=1,seekCount=0,maxAudibleError=0;
  f.player.seekTo=()=>seekCount++;
  f.player.getAvailablePlaybackRates=()=>[.5,.75,1,1.25,1.5,2];
  f.player.setPlaybackRate=r=>rate=r;
  for(let ms=0;ms<=4000;ms+=20){
   const t=10+ms/1000;
   if(ms%200===0)f.context.referenceCommand({running:true,audible:true,sessionTime:t,
    ...(ms<800?{prime:true}:{fadeMs:ms-800,fadeLeadMs:900,fadeDurationMs:2200})});
   if(f.player.volume>0){
    assert.ok(rate>=.75&&rate<=1.25);
    maxAudibleError=Math.max(maxAudibleError,Math.abs(t-f.player.time));
   }
   f.player.time+=rate*.02;f.advance(20);
  }
  assert.equal(seekCount,0);assert.equal(rate,1);
  assert.equal(f.player.volume,100);assert.ok(maxAudibleError<=.12,maxAudibleError);
 }
});

test('one full turn starts at zero, resumes in place and reports its end only once',()=>{
 const f=fixture(0,84);
 const play={turn:10,owner:true,running:true,audible:true,suspend:false};
 f.context.referenceCommand(play);
 assert.equal(f.player.time,0);
 f.player.time=65;f.advance(30000);
 assert.equal(f.player.playState,1);
 f.context.referenceCommand({...play,running:false,suspend:true});
 assert.equal(f.player.playState,2);
 f.context.referenceCommand(play);
 assert.equal(f.player.time,65);
 f.player.time=300;f.player.playState=0;
 f.player.events.onStateChange({data:0});
 f.player.events.onStateChange({data:0});
 f.context.referenceCommand(play);
 assert.equal(f.player.playState,0);
 assert.deepEqual(f.messages.filter(m=>m.type==='scan-reference-ended').map(m=>m.turn),[10]);
 f.context.referenceCommand({...play,turn:11});
 assert.equal(f.player.time,0);
 assert.equal(f.player.playState,1);
});
test('standby stays paused and a working wall takes over the logical track',()=>{
 const primary=fixture(0),wall=fixture(2);
 const play={turn:14,owner:true,running:true,audible:true,suspend:false};
 wall.context.referenceCommand({...play,owner:false,running:false,suspend:true});
 wall.advance(1000);
 assert.notEqual(wall.player.playState,1);
 primary.context.referenceCommand(play);
 primary.player.time=73;primary.advance(1000);
 primary.player.events.onError({data:150});
 for(const [k,v] of primary.storage)wall.storage.set(k,v);
 wall.context.referenceCommand(play);
 wall.advance(500);
 assert.equal(wall.player.time,73);
 assert.equal(wall.player.muted,false);
 assert.ok(wall.messages.some(m=>m.type==='scan-reference-time'&&m.index===0&&m.source.running));
 wall.player.events.onStateChange({data:0});
 assert.equal(wall.messages.at(-1).turn,14);
});
test('late wall follower uses the shared position and ignores inactive ends',()=>{
 const f=fixture(3);
 f.context.referenceCommand({turn:16,owner:true,running:true,audible:true,sessionTime:101});
 assert.equal(f.player.time,101);
 f.context.referenceCommand({turn:17,owner:false,running:false,suspend:true});
 f.player.events.onStateChange({data:0});
 assert.ok(!f.messages.some(m=>m.type==='scan-reference-ended'));
});

test('healthy full turns keep a preview and two wall mirrors, then overlap gains near the end',()=>{
 const [a,b,wa,wb]=[0,1,2,3].map(i=>fixture(i));
 const play={mixTurn:21,mixLead:2.2,running:true,suspend:false};
 a.context.referenceCommand({...play,audible:true,owner:true});
 b.context.referenceCommand({...play,audible:false,owner:false});
 for(const wall of [wa,wb])wall.context.referenceCommand({...play,audible:false,source:{stamp:Date.now(),running:true,time:1}});
 for(const f of [a,b,wa,wb]){f.advance(1000);assert.equal(f.player.playState,1);}
 assert.equal(b.player.muted,true);
 a.player.time=298;a.advance(500);
 assert.equal(a.messages.filter(m=>m.type==='scan-reference-ended'&&m.turn===21).length,1);
 b.player.time=200;
 b.context.referenceCommand({...play,audible:false,prepare:true});
 b.advance(100);
 assert.equal(b.player.time,0);
 const swap={...play,mixTurn:22,fadeMs:1600,fadeLeadMs:1600,fadeDurationMs:2000};
 a.context.referenceCommand({...swap,audible:false});
 b.context.referenceCommand({...swap,audible:true});
 a.advance(1000);b.advance(1000);
 assert.equal(a.player.volume,50);assert.equal(b.player.volume,50);
 assert.equal(a.player.muted,false);assert.equal(b.player.muted,false);
});

for(const mode of [{turn:12},{mixTurn:12,mixLead:2}]){
 test('followers wait for the host after local end in '+Object.keys(mode)[0],()=>{
  const f=fixture();
  f.context.referenceCommand({...mode,following:true,owner:true,running:true,audible:true,suspend:false});
  f.advance(1000);
  f.player.time=300;
  f.player.playState=0;
  f.player.events.onStateChange({data:0});
  f.advance(30000);
  assert.deepEqual(f.messages.filter(m=>['scan-reference-ended','scan-reference-start'].includes(m.type)),[]);
 });
}

test('a sustained 200 ms lead or lag starts trimming within three samples',()=>{
 for(const sign of [-1,1]){
  const f=androidFollower(),rates=[];
  f.player.playState=1;
  f.player.getAvailablePlaybackRates=()=>[.75,1,1.25];
  f.player.setPlaybackRate=r=>rates.push(r);
  f.send(10+.2*sign);
  for(let i=1;i<=2;i++){f.player.time=10+i*.08;f.advance(80);}
  assert.deepEqual(rates,[1+.25*sign]);
  f.send(10.26,false);
  assert.equal(f.player.time,10.26);
  assert.equal(rates.at(-1),1);
 }
});

test('a wall mirror trims drift without a seek and releases at alignment',()=>{
 const f=fixture(2),rates=[];
 f.player.playState=1;
 f.player.time=10;
 f.player.getAvailablePlaybackRates=()=>[.75,1,1.25];
 f.player.setPlaybackRate=r=>rates.push(r);
 const send=time=>f.context.referenceCommand({running:true,suspend:false,source:{time,stamp:Date.now(),running:true}});
 send(10.2);
 assert.equal(f.player.time,10);
 assert.deepEqual(rates,[1.25]);
 send(10.01);f.advance(250);
 assert.deepEqual(rates,[1.25,1]);
});

test('an interrupted playing stream skips frozen frames once without extending its reload deadline',()=>{
 const f=androidFollower();
 f.advance(1000);f.player.playState=1;f.send(10);
 f.player.playState=3;f.send(10);
 f.advance(2100);f.send(12.1);
 assert.equal(f.player.time,10);
 f.advance(200);f.send(12.3);
 assert.ok(Math.abs(f.player.time-12.7)<1e-6);
 f.advance(4000);f.send(16.3);
 assert.equal(f.retries.length,1);
 f.advance(1800);f.send(18.1);
 assert.deepEqual(f.reloads,[['RFglU47Mxyg',18.1]]);
});

test('a superseded incoming player cannot unmute on a later clock update',()=>{
 const f=androidFollower();
 f.player.playState=1;
 f.player.isMuted=()=>f.player.muted;
 const run={following:true,running:true,fadeMs:2500,fadeLeadMs:800,fadeDurationMs:2000};
 f.context.referenceCommand({...run,audible:true,mixTurn:2,sessionTime:11});
 f.advance(300);
 for(let i=0;i<12;i++){
  f.player.time=11.3+i*.05;
  f.context.referenceCommand({...run,audible:false,mixTurn:3,sessionTime:f.player.time});
  f.player.time+=.05;f.advance(50);
 }
 assert.equal(f.player.muted,true);
 assert.equal(f.player.volume,0);
});
