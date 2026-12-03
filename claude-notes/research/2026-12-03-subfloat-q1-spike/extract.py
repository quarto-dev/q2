import sys, re
from html.parser import HTMLParser

class P(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.stack = []      # (tag, id, classes)
        self.lines = []
        self.cap = None      # (owner, [text])
        self.ref = None
        self.in_main = False
        self.cap_depth = 0
    def owner(self):
        for t, i, c in reversed(self.stack):
            if i and re.match(r'(fig|tbl)-', i):
                return i
        return '-'
    def handle_starttag(self, tag, attrs):
        a = dict(attrs); i = a.get('id', ''); c = a.get('class', '')
        if tag in ('img','br','hr','meta','link','input'):
            if tag == 'img' and self.in_body:
                pass
            return
        self.stack.append((tag, i, c))
        if i and re.match(r'(fig|tbl)-', i):
            self.lines.append("ELEM <%s id=%s class=%r>" % (tag, i, c))
        if tag == 'figcaption' or tag == 'caption':
            self.cap = (self.owner(), []); self.cap_depth = len(self.stack)
        if tag == 'a' and a.get('href','').startswith('#fig-') or tag == 'a' and a.get('href','').startswith('#tbl-'):
            self.ref = (a['href'], [])
    in_body = True
    def handle_endtag(self, tag):
        if self.ref and tag == 'a':
            self.lines.append("REF %s -> %r" % (self.ref[0], ''.join(self.ref[1]).strip())); self.ref = None
        if self.cap and tag in ('figcaption','caption') and len(self.stack) == self.cap_depth:
            self.lines.append("CAP owner=%s: %r" % (self.cap[0], re.sub(r'\s+',' ',''.join(self.cap[1])).strip())); self.cap = None
        for k in range(len(self.stack)-1, -1, -1):
            if self.stack[k][0] == tag:
                del self.stack[k:]; break
    def handle_data(self, d):
        if self.cap: self.cap[1].append(d)
        if self.ref: self.ref[1].append(d)

def summarize(path):
    p = P(); p.feed(open(path, encoding='utf-8').read()); return p.lines

if __name__ == '__main__':
    for l in summarize(sys.argv[1]): print(l)
