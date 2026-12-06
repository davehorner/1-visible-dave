"""Regenerate the viewer's losslessly compressed STL assets from the exports."""
from pathlib import Path
import gzip,hashlib,json
root=Path(__file__).resolve().parents[1]
records=[]
for name,source in [('brain-tissue.stl.gz','brain-high-resolution-life-size-mm.stl'),('brain-itk.stl.gz','brain-itk-high-resolution-life-size-mm.stl')]:
    original=(root/'exports'/source).read_bytes()
    compressed=gzip.compress(original,compresslevel=9,mtime=0)
    target=root/'assets'/name
    target.write_bytes(compressed)
    assert gzip.decompress(compressed)==original
    records.append({'asset':name,'source':source,'stl_sha256':hashlib.sha256(original).hexdigest(),'compressed_bytes':len(compressed)})
(root/'assets/models.json').write_text(json.dumps(records,indent=2))
print(json.dumps(records,indent=2))
