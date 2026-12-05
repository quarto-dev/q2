import re,sys,html
t=open(sys.argv[1]).read()
m=re.search(r'<main.*?</main>',t,re.S)
t=m.group(0) if m else t
# strip scripts
t=re.sub(r'<script.*?</script>','',t,flags=re.S)
t=re.sub(r'\s+',' ',t)
for tag in re.findall(r'<(?:div|figure|table|figcaption|img|a|p|span|caption)\b[^>]*>',t):
    pass
# print ids, figcaptions, captions, refs
for m in re.finditer(r'<(div|figure|table|img)\b([^>]*)>',t):
    a=m.group(2)
    i=re.search(r'\bid="([^"]*)"',a)
    if i and re.match(r'(fig|tbl)-',i.group(1)): print(m.group(1),i.group(1),re.sub(r'\s+',' ',a)[:110])
for m in re.finditer(r'<(figcaption|caption)\b[^>]*>(.*?)</\1>',t):
    print('CAP:',html.unescape(re.sub('<[^>]+>','',m.group(2))))
for m in re.finditer(r'<a href="#((?:fig|tbl)-[^"]*)"[^>]*>(.*?)</a>',t):
    print('REF',m.group(1),'->',html.unescape(re.sub('<[^>]+>','',m.group(2))))
