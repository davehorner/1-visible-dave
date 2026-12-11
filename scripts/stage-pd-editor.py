"""Export editor assets from the published gpui-pd crate, sharing e_midi's engine."""
from pathlib import Path
import os,shutil,subprocess
root=Path(__file__).resolve().parent.parent
tools=root/'target/pd-tools'
subprocess.run(['cargo','install','gpui-pd','--version','=0.1.0','--locked',
    '--no-default-features','--features','web-assets','--bin','gpui-pd-assets',
    '--root',str(tools)],cwd=root,check=True)
output=root/'web/pd-editor'
assert output.resolve().is_relative_to(root.resolve()) and output.parent.resolve()==(root/'web').resolve()
if output.exists():shutil.rmtree(output)
binary=tools/'bin'/('gpui-pd-assets.exe' if os.name=='nt' else 'gpui-pd-assets')
subprocess.run([str(binary),str(output),'--shared-runtime','../../pd-runtime'],cwd=root,check=True)
