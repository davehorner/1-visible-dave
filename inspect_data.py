from pathlib import Path
import struct, json, array, zlib

def read(p):
    b=p.read_bytes(); pos=132; tags={}
    while pos+8<=len(b):
        g,e=struct.unpack_from('<HH',b,pos)
        if g==2:
            vr=b[pos+4:pos+6]; long=vr in [b'OB',b'OW',b'SQ',b'UN',b'UT']
            n=struct.unpack_from('<I' if long else '<H',b,pos+(8 if long else 6))[0]; start=pos+(12 if long else 8)
        else:
            n=struct.unpack_from('<I',b,pos+4)[0]; start=pos+8
        tags[g,e]=b[start:start+n]; pos=start+n
        if (g,e)==(0x7fe0,0x10): break
    return tags

files=sorted(Path('data').rglob('*.dcm')); datasets=[read(p) for p in files]
def txt(d,t): return d.get(t,b'').decode(errors='replace').strip('\x00 ')
def num(d,t): return int.from_bytes(d.get(t,b'\0\0'),'little')
fields={'modality':(8,0x60),'description':(8,0x103e),'rows':(0x28,0x10),'columns':(0x28,0x11),'spacing':(0x28,0x30),'thickness':(0x18,0x50),'orientation':(0x20,0x37),'bits':(0x28,0x100),'signed':(0x28,0x103),'photometric':(0x28,4)}
report={'files':len(files),'total_bytes':sum(p.stat().st_size for p in files)}
for name,t in fields.items(): report[name]=sorted(set(num(d,t) if name in ['rows','columns','bits','signed'] else txt(d,t) for d in datasets))
report['positions']=[txt(d,(0x20,0x32)) for d in datasets]
report['instances']=[txt(d,(0x20,0x13)) for d in datasets]
report['series_count']=len(set(txt(d,(0x20,0xe)) for d in datasets))
out=Path('inspection'); out.mkdir(exist_ok=True)
(out/'metadata.json').write_text(json.dumps(report,indent=2))
selected=[0,24,49,61,74,99,123]; tiles=[]
for i in selected:
    d=datasets[i]; a=array.array('h' if num(d,(0x28,0x103)) else 'H',d[0x7fe0,0x10]); s=sorted(a); lo=s[int(len(s)*.01)]; hi=s[int(len(s)*.99)]; tiles.append(bytes(max(0,min(255,int((v-lo)*255/max(1,hi-lo)))) for v in a))
w=num(datasets[0],(0x28,0x11)); h=num(datasets[0],(0x28,0x10)); width=w*len(tiles)
raw=b''.join(b'\0'+b''.join(t[y*w:(y+1)*w] for t in tiles) for y in range(h))
def chunk(k,v): return struct.pack('>I',len(v))+k+v+struct.pack('>I',zlib.crc32(k+v)&0xffffffff)
(out/'preview.png').write_bytes(b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',width,h,8,0,0,0,0))+chunk(b'IDAT',zlib.compress(raw))+chunk(b'IEND',b''))
print(json.dumps({k:v for k,v in report.items() if k not in ['positions','instances']},indent=2))
print('First/last position:',report['positions'][0],report['positions'][-1]); print('Preview slice numbers:',[i+1 for i in selected])
