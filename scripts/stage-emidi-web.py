"""Stage e_midi's embedded files using the application's build-script API."""
from pathlib import Path
import json, shutil, subprocess

root=Path(__file__).resolve().parent.parent
result=subprocess.run(['cargo','check','--locked','-p','brain-viewer','--lib',
    '--target','wasm32-unknown-unknown','--features','pd,pd-editor','--message-format=json'],
    cwd=root,stdout=subprocess.PIPE,text=True,encoding="utf-8")
if result.returncode:
    for line in result.stdout.splitlines():
        event=json.loads(line)
        if event.get('reason')=='compiler-message':
            print(event['message'].get('rendered',''))
    raise SystemExit(result.returncode)
sources=[]
for line in result.stdout.splitlines():
    event=json.loads(line)
    if event.get('reason')=='build-script-executed':
        source=Path(event['out_dir'])/'emidi-web'
        if source.is_dir(): sources.append(source)
assert len(sources)==1, f'Expected one e_midi asset bundle, found {sources}'
web=(root/'web').resolve()
for name in ['pd-runtime','pd-songs']:
    target=web/name
    assert target.resolve().parent==web, 'Unexpected generated asset directory'
    if target.exists(): shutil.rmtree(target)
    if name=='pd-runtime':shutil.copytree(sources[0]/name,target)
print('Staged shared Pd runtime; song content stays embedded in e_midi')

subprocess.run([__import__("sys").executable, str(root/"scripts/stage-pd-editor.py")], cwd=root, check=True)
