"""Repair this synthetic implicit-VR sagittal series without changing pixels."""
from pathlib import Path
import hashlib
import json
import struct
import zipfile

ROOT = Path(__file__).resolve().parent
SOURCE = ROOT / 'data' / 'visibledave-SAGITTAL_wrapped_spaced_fixed'
BACKUP = ROOT / 'inspection' / 'original_dicoms.zip'

def elements(b):
    assert b[128:132] == b'DICM'
    p = 132
    while p < len(b):
        g, e = struct.unpack_from('<HH', b, p)
        if g == 2:
            vr = b[p+4:p+6]
            long = vr in (b'OB', b'OW', b'SQ', b'UN', b'UT')
            n = struct.unpack_from('<I' if long else '<H', b, p+(8 if long else 6))[0]
            s = p+(12 if long else 8)
        else:
            n = struct.unpack_from('<I', b, p+4)[0]
            s = p+8
        assert n != 0xffffffff and s+n <= len(b), 'Unsupported element encoding'
        yield (g, e), p, s, s+n
        p = s+n
    assert p == len(b)

def value(b, tag):
    return next(b[s:end] for t, p, s, end in elements(b) if t == tag)

def repair(b):
    assert value(b, (2, 0x10)).rstrip(b'\0 ') == b'1.2.840.10008.1.2'
    orientation = value(b, (0x20, 0x37)).decode().strip()
    assert orientation == '1\\0\\0\\0\\1\\0', 'Expected original axial placeholder'
    old = [float(x) for x in value(b, (0x20, 0x32)).decode().split('\\')]
    assert old[:2] == [0, 0]
    # +column = posterior (+Y), +row = inferior (-Z); normal = -X.
    changes = {(0x20, 0x37): '0\\1\\0\\0\\0\\-1',
               (0x20, 0x32): f'{-old[2]:g}\\0\\0'}
    chunks = [b[:132]]
    for tag, p, s, end in elements(b):
        if tag in changes:
            v = changes[tag].encode('ascii')
            if len(v) % 2: v += b' '
            chunks.append(struct.pack('<HHI', *tag, len(v)) + v)
        else:
            chunks.append(b[p:end])
    fixed = b''.join(chunks)
    # Verify every unchanged attribute, including the entire pixel payload.
    before = {t: b[s:end] for t, p, s, end in elements(b)}
    after = {t: fixed[s:end] for t, p, s, end in elements(fixed)}
    assert before.keys() == after.keys()
    assert all(after[t] == v for t, v in before.items() if t not in changes)
    return fixed

def main():
    files = sorted(SOURCE.glob('*.dcm'))
    assert len(files) == 124
    assert not BACKUP.exists(), 'Backup already exists; refusing to overwrite originals'
    originals = {p: p.read_bytes() for p in files}
    corrected = {p: repair(b) for p, b in originals.items()}
    positions = [tuple(float(x) for x in value(b, (0x20, 0x32)).decode().split('\\')) for b in corrected.values()]
    assert len(set(positions)) == 124
    assert all(abs(positions[i+1][0]-positions[i][0]+1.5) < 1e-8 for i in range(123))
    BACKUP.parent.mkdir(exist_ok=True)
    with zipfile.ZipFile(BACKUP, 'x', zipfile.ZIP_DEFLATED) as z:
        for p, b in originals.items(): z.writestr(p.name, b)
    with zipfile.ZipFile(BACKUP) as z:
        assert all(z.read(p.name) == b for p, b in originals.items())
    for p, b in corrected.items():
        p.write_bytes(b)
        assert p.read_bytes() == b
    report = {'files_corrected': len(files), 'orientation': [0, 1, 0, 0, 0, -1],
              'first_position_mm': positions[0], 'last_position_mm': positions[-1],
              'slice_spacing_mm': 1.5, 'all_other_attributes_and_pixels_unchanged': True,
              'laterality': 'Unverified. Increasing file order assigned to negative patient X.',
              'original_sha256': {p.name: hashlib.sha256(b).hexdigest() for p, b in originals.items()}}
    (BACKUP.parent / 'orientation_repair.json').write_text(json.dumps(report, indent=2))
    print('Corrected and verified 124 files; all pixel data unchanged. Originals:', BACKUP)

if __name__ == '__main__': main()
