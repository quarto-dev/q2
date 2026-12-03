import sys, re, os
sys.path.insert(0, os.path.dirname(__file__))
from extract import summarize
root = sys.argv[1]
names = sorted(f[:-5] for f in os.listdir(os.path.join(root, 'q1')) if f.endswith('.html'))
def cond(path, log):
    lines = summarize(path)
    ids, caps, refs = [], [], []
    for l in lines:
        m = re.match(r"ELEM <(\w+) id=(\S+) class=(.*)>$", l)
        if m and m.group(1) != 'figcaption':
            ids.append(m.group(2))
        m = re.match(r"CAP owner=(.*?)(-caption)?(-[0-9a-f]{8}-[0-9a-f-]{27})?: (.*)$", l)
        if m: caps.append("%s=%s" % (m.group(1), m.group(4)))
        m = re.match(r"REF #(\S+) -> '(.*)'$", l)
        if m: refs.append("%s=%s" % (m.group(1), m.group(2).replace('\\xa0', ' ')))
    warns = []
    try:
        for ln in open(log, encoding='utf-8', errors='replace'):
            if re.search(r'WARN|unable to resolve|Unable to resolve', ln): warns.append(ln.strip()[:110])
    except FileNotFoundError: pass
    return ids, caps, refs, warns
for n in names:
    print("=" * 8, n)
    for t in ('q1', 'q2'):
        ids, caps, refs, warns = cond(os.path.join(root, t, n + '.html'), os.path.join(root, t, n + '.log'))
        print(" %s ids : %s" % (t, ' '.join(ids)))
        print(" %s caps: %s" % (t, ' | '.join(caps)))
        print(" %s refs: %s" % (t, '; '.join(refs)))
        if warns: print(" %s warn: %s" % (t, ' // '.join(sorted(set(warns)))[:300]))
