"""Serve the production build under its GitHub Pages project path on localhost."""
from pathlib import Path
from http.server import SimpleHTTPRequestHandler,ThreadingHTTPServer
from urllib.parse import urlsplit

ROOT=Path(__file__).resolve().parents[1]/'dist/pages'
PREFIX='/1-visible-dave/'

class Handler(SimpleHTTPRequestHandler):
    def __init__(self,*args,**kwargs):super().__init__(*args,directory=str(ROOT),**kwargs)
    def do_GET(self):
        path=urlsplit(self.path).path
        if path=='/':
            self.send_response(302);self.send_header('Location',PREFIX);self.end_headers();return
        if not path.startswith(PREFIX):self.send_error(404);return
        super().do_GET()
    def translate_path(self,path):
        return super().translate_path('/'+urlsplit(path).path.removeprefix(PREFIX))

if __name__=='__main__':
    assert (ROOT/'index.html').is_file(),'Build dist/pages first'
    print('Pages preview: http://127.0.0.1:8766'+PREFIX,flush=True)
    ThreadingHTTPServer(('127.0.0.1',8766),Handler).serve_forever()
