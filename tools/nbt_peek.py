import sys,struct
# Network little-endian NBT reader (varint lengths, zigzag ints)
class R:
    def __init__(s,b): s.b=b; s.i=0
    def u8(s): v=s.b[s.i]; s.i+=1; return v
    def uvar(s):
        r=0;sh=0
        while True:
            c=s.u8(); r|=(c&0x7f)<<sh; sh+=7
            if not c&0x80: return r
    def zz(s): v=s.uvar(); return (v>>1)^-(v&1)
    def string(s): n=s.uvar(); v=s.b[s.i:s.i+n].decode(); s.i+=n; return v
    def tag(s,t):
        if t==1: v=struct.unpack('<b',s.b[s.i:s.i+1])[0]; s.i+=1; return v
        if t==2: v=struct.unpack('<h',s.b[s.i:s.i+2])[0]; s.i+=2; return v
        if t==3: return s.zz()
        if t==4: return s.zz()
        if t==5: v=struct.unpack('<f',s.b[s.i:s.i+4])[0]; s.i+=4; return v
        if t==6: v=struct.unpack('<d',s.b[s.i:s.i+8])[0]; s.i+=8; return v
        if t==7: n=s.zz(); v=s.b[s.i:s.i+n]; s.i+=n; return ('bytes',len(v))
        if t==8: return s.string()
        if t==9:
            et=s.u8(); n=s.zz(); return [s.tag(et) for _ in range(n)]
        if t==10:
            d={}
            while True:
                et=s.u8()
                if et==0: return d
                k=s.string(); d[k]=s.tag(et)
        if t==11: n=s.zz(); return [s.zz() for _ in range(n)]
        raise Exception('tag %d at %d'%(t,s.i))
    def root(s):
        t=s.u8(); name=s.string(); return s.tag(t)
b=open(sys.argv[1],'rb').read(); r=R(b); v=r.root()
print(type(v), len(v), r.i, len(b))
import itertools
for k,x in itertools.islice(v.items() if isinstance(v,dict) else enumerate(v),5): print(k, str(x)[:300])
