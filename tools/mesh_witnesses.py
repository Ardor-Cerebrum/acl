"""Recheck recorded triangle crossings in original project STL files.
Usage: python3 tools/mesh_witnesses.py ../projects
Run tools/projects.py --fetch first. No geometry library is needed.
"""
import base64
import hashlib
import json
import math
from pathlib import Path
import struct
import sys

def sub(a,b):
    return tuple(x-y for x,y in zip(a,b))

def dot(a,b):
    return sum(x*y for x,y in zip(a,b))

def cross(a,b):
    return (a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0])

def orientation(a,b,c):
    u,v = sub(b,a),sub(c,a)
    return u[0]*v[1]-u[1]*v[0]

def verify(root,r):
    raw=(root/r['path']).read_bytes()
    if hashlib.sha256(raw).hexdigest()!=r['sha256']:
        raise ValueError('source hash mismatch')
    data=base64.b64decode(raw.strip(),validate=True)
    # Every finite binary32 coordinate is an integer multiple of 2^-149.
    # Use that common scale for exact signs. Indices start at zero.
    def tri(i):
        row=struct.unpack_from('<12fH',data,84+50*i)
        return [tuple(int(math.ldexp(x,149)) for x in row[k:k+3]) for k in (3,6,9)]
    def edge(t,i):
        return t[i],t[(i+1)%3]
    if w:=r.get('coplanar_crossing'):
        a,b=map(tri,w['triangles'])
        if len({p[2] for p in a+b})!=1:
            return False
        p,q=edge(a,w['edges'][0])
        x,y=edge(b,w['edges'][1])
        return (orientation(p,q,x)*orientation(p,q,y)<0
                and orientation(x,y,p)*orientation(x,y,q)<0)
    w=r['strict_crossing']
    a,b,c=tri(w['face_triangle'])
    p,q=edge(tri(w['edge_triangle']),w['edge_index'])
    d=sub(q,p)
    # Strictly opposite sides of the supporting plane. The line through
    # the segment also passes strictly inside all three sides of the triangle.
    normal=cross(sub(b,a),sub(c,a))
    sides=[dot(d,cross(sub(x,p),sub(y,p))) for x,y in ((a,b),(b,c),(c,a))]
    return (dot(normal,sub(p,a))*dot(normal,sub(q,a))<0
            and (min(sides)>0 or max(sides)<0))

if __name__ == "__main__":
    checks = json.loads(Path(__file__).with_name("mesh-crossings.json").read_text())
    for entry in checks:
        if not verify(Path(sys.argv[1]), entry):
            raise ValueError(entry["path"])
        print(entry["source_part"], "crossing confirmed")
