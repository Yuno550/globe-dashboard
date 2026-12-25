import re, sys, gzip, base64, collections
# smallest real buildings: one plain with walls and solid, one with a BuildingPart, and a Flugdach
buf=[];inb=False;best={};stat=[];kinds=collections.Counter()
for l in sys.stdin:
    if '<bldg:Building ' in l: inb=True;buf=[]
    if inb: buf.append(l)
    if '</bldg:Building>' in l:
        inb=False;b=''.join(buf)
        k=('part' if 'bldg:BuildingPart' in b else 'plain') + (' wall' if '<bldg:WallSurface' in b else '') + (' solid' if '<bldg:lod2Solid' in b else '') + (' roof' if '<bldg:RoofSurface' in b else '')
        o=re.search(r'"OBJEKTART">\s*<gen:value>([^<]*)',b); o=o.group(1) if o else None
        kinds[(k,o)]+=1
        if k not in best or len(b)<len(best[k]): best[k]=b
        if len(stat)<4000:
            g=[float(x) for x in re.findall(r'"GELAENDEPUNKT">\s*<gen:value>([^<]*)',b)]
            m=[float(x) for x in re.findall(r'<bldg:measuredHeight[^>]*>([\d.]+)<',b)]
            z=[float(v) for p in re.findall(r'<gml:posList>([^<]*)',b) for v in p.split()[2::3]]
            if len(g)==1 and z: stat.append((g[0]-min(z), max(z)-g[0], m[0] if m else -1))
print("kinds",kinds.most_common(30))
q=lambda i:[round(sorted(s[i] for s in stat)[int(len(stat)*f)],2) for f in (0,.05,.25,.5,.75,.95,.999)]
print("ground minus lowest corner",q(0),"top minus ground",q(1),"top minus ground minus measured",[round(sorted(s[1]-s[2] for s in stat)[int(len(stat)*f)],2) for f in (0,.05,.5,.95,.999)])
for k,b in best.items(): print("SAMPLE",k,len(b),base64.b64encode(gzip.compress(b.encode(),9)).decode() if len(b)<60000 else 'long')
