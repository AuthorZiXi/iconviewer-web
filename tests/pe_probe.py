#!/usr/bin/env python3
"""Independent PE resource lister used to cross-check the Rust parser."""
import struct, sys

def u16(d,o): return struct.unpack_from('<H',d,o)[0]
def u32(d,o): return struct.unpack_from('<I',d,o)[0]

def parse(d):
    if d[:2]!=b'MZ': return None
    pe=u32(d,0x3c)
    if d[pe:pe+4]!=b'PE\0\0': return None
    coff=pe+4
    nsec=u16(d,coff+2); optsize=u16(d,coff+16); opt=coff+20
    magic=u16(d,opt)
    if magic==0x10b: dir_off=opt+96
    elif magic==0x20b: dir_off=opt+112
    else: return None
    rsrc_rva=u32(d,dir_off+16); rsrc_size=u32(d,dir_off+20)
    secs=[]
    st=opt+optsize
    for i in range(nsec):
        o=st+i*40
        secs.append((u32(d,o+12),max(u32(d,o+8),u32(d,o+16)),u32(d,o+20)))
    def rva2off(rva):
        for va,size,raw in secs:
            if va<=rva<va+size: return raw+(rva-va)
        return None
    base=rva2off(rsrc_rva)
    if base is None: return None
    types=[]
    def walk(rel,depth,path):
        o=base+rel
        named=u16(d,o+12); ids=u16(d,o+14)
        for i in range(named+ids):
            e=o+16+i*8
            nf=u32(d,e); of=u32(d,e+4)
            if nf&0x80000000:
                so=base+(nf&0x7fffffff); ln=u16(d,so); name=d[so+2:so+2+ln*2].decode('utf-16le','replace')
                ident=None
            else:
                name=None; ident=nf&0xffff
            if depth==0:
                types.append((ident,name))
            if of&0x80000000: walk(of&0x7fffffff,depth+1,path+[(ident,name)])
            elif depth==2:
                pass
    walk(0,0,[])
    return types

for p in sys.argv[1:]:
    d=open(p,'rb').read()
    types=parse(d)
    print(p, len(d), types if types is not None else 'not PE')
