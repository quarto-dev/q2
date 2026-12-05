import zipfile,sys,re
z=zipfile.ZipFile(sys.argv[1]); x=z.read("word/document.xml").decode()
# per paragraph text, with table markers
x=re.sub(r'<w:tbl>','\n[TBL]',x); x=re.sub(r'</w:tbl>','\n[/TBL]',x)
for p in re.findall(r'(\[/?TBL\]|<w:p[ >].*?</w:p>)',x,flags=re.S):
    if p.startswith('['): print(p); continue
    st=re.search(r'<w:pStyle w:val="([^"]+)"',p)
    bm=re.findall(r'<w:bookmarkStart[^>]*w:name="([^"]+)"',p)
    fl=re.findall(r'<w:instrText[^>]*>([^<]*)',p)
    t=''.join(re.findall(r'<w:t[^>]*>([^<]*)</w:t>',p))
    if t or fl or bm: print(f"  [{st.group(1) if st else ''}] {t!r} bm={bm} fld={[f.strip() for f in fl]}")
