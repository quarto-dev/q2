import re,sys,os
openre=re.compile(r'^(\s*)(:{3,})\s*\{([^}]*)\}\s*$')
idre=re.compile(r'#((?:fig|tbl|lst)-[\w.-]+)')
def scan(path):
    try: lines=open(path,encoding='utf8').read().split('\n')
    except: return []
    hits=[]; stack=[]  # (colons,id,line, kinds_inside)
    infence=False
    for n,l in enumerate(lines,1):
        if re.match(r'^\s*(```|~~~)',l): infence = not infence; continue
        if infence: continue
        m=openre.match(l)
        if m:
            i=idre.search(m.group(3)); stack.append([len(m.group(2)),i.group(1) if i else None,n,[]]); continue
        m2=re.match(r'^\s*(:{3,})\s*$',l)
        if m2 and stack:
            d=stack.pop()
            if d[1] and d[3]: hits.append((path,d[2],d[1],d[3]))
            continue
        for i in idre.findall(l):
            for d in stack:
                if d[1] and i!=d[1] and i.startswith(d[1].split('-')[0]+'-'): d[3].append(i)
    return hits
tot=0;files=set()
for root in sys.argv[1:]:
    for dp,dn,fn in os.walk(root):
        if '/node_modules' in dp or '/.git' in dp or '/target' in dp: continue
        for f in fn:
            if f.endswith(('.qmd','.md','.ipynb','.Rmd')):
                for h in scan(os.path.join(dp,f)):
                    tot+=1; files.add(h[0]); print(h[0],h[1],h[2],h[3][:3])
print('TOTAL divs',tot,'files',len(files))
