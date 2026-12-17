"""Check scanner runtime class definitions, not merely DEX references, in an APK."""
import struct,sys,zipfile
REQUIRED={"Lorg/visibledave/brain/MainActivity;","Lorg/visibledave/brain/MainActivity$ReferenceBridge;","Lcom/journeyapps/barcodescanner/CaptureActivity;","Lcom/journeyapps/barcodescanner/CaptureManager;","Landroidx/core/content/ContextCompat;","Landroidx/core/app/ActivityCompat;","Landroidx/fragment/app/Fragment;"}
def defined_classes(data):
    def u32(offset):return struct.unpack_from("<I",data,offset)[0]
    strings=u32(60);types=u32(68);count=u32(96);classes=u32(100)
    for index in range(count):
        class_index=u32(classes+index*32)
        string_index=u32(types+class_index*4)
        pos=u32(strings+string_index*4)
        while data[pos]&128:pos+=1
        pos+=1
        yield data[pos:data.index(b"\0",pos)].decode("utf-8")
def needed_libraries(data):
    if data[:6] != b"\x7fELF\x02\x01":
        raise ValueError("Expected an ELF64 little-endian Android library")
    offset=struct.unpack_from("<Q",data,32)[0]
    size,count=struct.unpack_from("<HH",data,54)
    headers=[struct.unpack_from("<IIQQQQQQ",data,offset+i*size) for i in range(count)]
    dynamic=next(p for p in headers if p[0]==2)
    entries=[]
    for at in range(dynamic[2],dynamic[2]+dynamic[5],16):
        tag,value=struct.unpack_from("<qQ",data,at)
        if tag==0:break
        entries.append((tag,value))
    table=next(value for tag,value in entries if tag==5)
    segment=next(p for p in headers if p[0]==1 and p[3]<=table<p[3]+p[5])
    table_offset=segment[2]+table-segment[3]
    result=set()
    for tag,value in entries:
        if tag==1:
            start=table_offset+value
            result.add(data[start:data.index(b"\0",start)].decode("ascii"))
    return result

def check(path):
    found=set()
    with zipfile.ZipFile(path) as apk:
        for name in apk.namelist():
            if name.startswith("classes") and name.endswith(".dex"):found.update(defined_classes(apk.read(name)))
            if name.startswith("lib/") and name.endswith("/libbrain_viewer.so"):
                if "libc++_shared.so" in needed_libraries(apk.read(name)):
                    runtime=name.rsplit("/",1)[0]+"/libc++_shared.so"
                    if runtime not in apk.namelist():raise SystemExit("APK missing required native runtime: "+runtime)
    missing=REQUIRED-found
    if missing:raise SystemExit("APK missing QR scanner runtime classes: "+", ".join(sorted(missing)))
    print(f"APK native dependencies and scanner runtime verified ({len(REQUIRED)} required class definitions)")
if __name__=="__main__":check(sys.argv[1])
