"""Stage browser support from the exact gpui-pd source selected by Cargo.lock."""
from pathlib import Path
import json
import hashlib
import shutil
import subprocess

root = Path(__file__).resolve().parent.parent
metadata = json.loads(subprocess.check_output([
    'cargo', 'metadata', '--locked', '--format-version', '1',
    '--filter-platform', 'wasm32-unknown-unknown'
], cwd=root))
packages = [p for p in metadata['packages'] if p['name'] == 'gpui-pd']
assert len(packages) == 1, 'Expected one resolved gpui-pd version'
source = Path(packages[0]['manifest_path']).parent
output = root / 'web/pd-editor'
assert output.resolve().is_relative_to(root.resolve())
files = {f'web/{p.name}': p for p in (source / 'web').glob('*.js')}
files.update({
    'help-source.json': source / 'help-release.json',
    'library/manifest.json': source / 'public/library/core-manifest.json',
    'library/assets.bin': source / 'public/library/core-assets.bin',
})
files.update({f'licenses/{p.name}': p for p in (source / 'public/licenses').glob('*') if p.is_file()})
for name, path in files.items():
    target = output / name
    target.parent.mkdir(parents=True, exist_ok=True)
    if name == 'help-source.json':
        target.write_text(json.dumps({'enabled': True, 'release': json.loads(path.read_text(encoding='utf-8'))}), encoding='utf-8')
    elif name.startswith('web/'):
        text = path.read_text(encoding='utf-8')
        for old, new in [('./engine/pd-engine.wasm', '../../pd-runtime/engine/pd-engine.wasm'),
                         ('./engine/pd-engine.js', '../../pd-runtime/engine/pd-engine.js'),
                         ('./live-engine.js', '../../pd-runtime/live-engine.js')]:
            text = text.replace(repr(old), json.dumps(new))
        target.write_text(text, encoding='utf-8', newline='\n')
    else:
        shutil.copy2(path, target)
engine = root / 'web/pd-runtime/engine/pd-engine.wasm'
(output / 'build-info.json').write_text(json.dumps({'assets': [{
    'file': 'web/engine/pd-engine.wasm',
    'sha256': hashlib.sha256(engine.read_bytes()).hexdigest(),
}]}), encoding='utf-8')
print(f"Staged {len(files)} editor assets from gpui-pd {packages[0]['version']}")
