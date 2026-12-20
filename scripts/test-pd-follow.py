"""Run after trunk build --release --locked --public-url /.

Inject host checkpoints at the PD browser boundary, without requiring BLE.
Usage: python scripts/test-pd-follow.py dist/web [--chrome PATH]
"""
import argparse
import functools
import http.server
import pathlib
import shutil
import subprocess
import tempfile
import threading

TEST = """<script>
let dispatched=0;const post=MessagePort.prototype.postMessage;
MessagePort.prototype.postMessage=function(m,...rest){if(m?.type==='session-playback')dispatched=m.generation;return post.call(this,m,...rest)};
const log=x=>fetch('/_pd',{method:'POST',body:String(x).slice(0,250)});
addEventListener("error",e=>log(e.message||e.target.src));
addEventListener("unhandledrejection",e=>log(e.reason));
const wait=ms=>new Promise(r=>setTimeout(r,ms));
(async()=>{
 for(let i=0;!globalThis.pdHost?.documentContext&&i<150;i++)await wait(200);
 if(!globalThis.pdHost?.documentContext){throw Error('PD host did not start')}
 const state=()=>{try{return [JSON.parse(pdHost.documentContext()).currentExample?.id,wasmBindings.pd_editor_command('title',''),Array.from(pdHost.levels()).slice(0,4)]}catch(e){return String(e)}};
 for(let i=0;i<100&&state()[0]!=='editor-demo';i++)await wait(100);
 if(state()[0]!=='editor-demo')throw Error('Bundled starter not recognized: '+JSON.stringify(state()));
 let generation=0,layout=0;
 for(const example of ['fuego-salsa','test-javascript-creation','shepard','analog-sequencer','fuego-salsa']){
  generation++;
  const creation=example==='test-javascript-creation';
  const checkpoint=(layout,ms)=>pdHost.dispatch('session-playback',JSON.stringify({age:10,frame:{example,generation,running:true,ms,layout,events:[],baseline:[]}}));
  // A late joiner receives the completed host layout before its local loadbang.
  if(creation)checkpoint(2123379116,0);
  for(let i=0;i<14;i++){
    layout=0;
    if(state()[0]===example){
      const doc=wasmBindings.pd_editor_command('live-document','');
      if(creation){
        const {nodes,wires}=JSON.parse(doc);
        const button=nodes.find(n=>n.text.includes('gpui-js-created-trigger')&&n.text.startsWith('bng '));
        const action=nodes.find(n=>n.text==='js onbang');
        if(!button||!action||!wires.some(w=>w.from===button.id&&w.to===action.id)){
          await wait(200);
          continue;
        }
      }
      layout=JSON.parse(wasmBindings.pd_editor_command('session-playback-layout',doc))[0];
    }
    if(!creation)checkpoint(layout,i*400);
    await wait(400);
    if(i>2&&layout&&dispatched===generation)break;
  }
  if(state()[0]!==example||!layout||dispatched!==generation)throw Error('Failed '+example+': '+JSON.stringify(state()));
  await log(example+' layout='+layout+' worklet='+dispatched+' => '+JSON.stringify(state()));
 }
 await log('PASS');
})().catch(e=>log('FAIL '+e));
</script>"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("build", type=pathlib.Path)
    parser.add_argument("--chrome", default=shutil.which("chrome") or shutil.which("chromium"))
    args = parser.parse_args()
    if not args.chrome:
        parser.error("Specify a Chrome executable with --chrome")
    page = (args.build / "index.html").read_text(encoding="utf8")
    page = page.replace("<head>", "<head>" + TEST, 1).encode()
    finished = threading.Event()
    passed = threading.Event()

    class Handler(http.server.SimpleHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_GET(self):
            if self.path != "/?pd":
                return super().do_GET()
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
            self.end_headers()
            self.wfile.write(page)

        def do_POST(self):
            if self.path != "/_pd":
                return self.send_error(404)
            line = self.rfile.read(min(1024, int(self.headers["Content-Length"]))).decode()
            print(line, flush=True)
            self.send_response(204)
            self.end_headers()
            if line == "PASS":
                passed.set()
            if passed.is_set() or line.startswith("FAIL "):
                finished.set()

    handler = functools.partial(Handler, directory=str(args.build.resolve()))
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler) as server, \
            tempfile.TemporaryDirectory(prefix="pd-follow-", ignore_cleanup_errors=True) as profile:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        chrome = subprocess.Popen([
            args.chrome, "--headless=new", "--no-first-run", "--user-data-dir=" + profile,
            "--autoplay-policy=no-user-gesture-required", "--enable-unsafe-webgpu",
            "--enable-unsafe-swiftshader", "--mute-audio",
            f"http://127.0.0.1:{server.server_port}/?pd",
        ])
        try:
            if not finished.wait(75):
                raise SystemExit("Timed out waiting for the PD browser test")
            if not passed.is_set():
                raise SystemExit("PD browser test failed")
        finally:
            chrome.terminate()
            chrome.wait(timeout=10)
            server.shutdown()


if __name__ == "__main__":
    main()
