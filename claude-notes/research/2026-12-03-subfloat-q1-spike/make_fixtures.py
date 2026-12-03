import json, sys, os
out = sys.argv[1]
os.makedirs(out, exist_ok=True)
PNG = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="

def src(lines):
    return [l + "\n" for l in lines[:-1]] + [lines[-1]]

def outs(kinds):
    res = []
    for k in kinds:
        if k == "png":
            res.append({"output_type": "display_data", "metadata": {},
                        "data": {"image/png": PNG, "text/plain": ["<Figure>"]}})
        elif k == "html":
            res.append({"output_type": "display_data", "metadata": {},
                        "data": {"text/html": ["<p><b>HTML output</b></p>"], "text/plain": ["HTML output"]}})
    return res

def code(opts, kinds):
    lines = ["#| " + o for o in opts] + ["#| echo: false", "plot()"]
    return {"cell_type": "code", "execution_count": 1, "metadata": {},
            "source": src(lines), "outputs": outs(kinds)}

def md(text):
    return {"cell_type": "markdown", "metadata": {}, "source": src(text.split("\n"))}

def nb(title, cells):
    front = {"cell_type": "raw", "metadata": {}, "source": src(["---", "title: " + title, "format: html", "---"])}
    return {"cells": [front] + cells,
            "metadata": {"kernelspec": {"display_name": "Python 3", "language": "python", "name": "python3"},
                         "language_info": {"name": "python"}},
            "nbformat": 4, "nbformat_minor": 5}

AFTER = [code(["label: fig-after", 'fig-cap: "After"'], ["png"]),
         md("Refs: @fig-g, @fig-g-1, @fig-g-2, @fig-after.")]

cases = {
 "j01_group":        (['label: fig-g', 'fig-cap: "Group"', 'fig-subcap: ["A", "B"]'], ["png", "png"]),
 "j02_nosubcap_cap": (['label: fig-g', 'fig-cap: "Cap"'], ["png", "png"]),
 "j03_nosubcap_nocap": (['label: fig-g'], ["png", "png"]),
 "j04_caplist":      (['label: fig-g', 'fig-cap: ["C1", "C2"]'], ["png", "png"]),
 "j05_mixed":        (['label: fig-g', 'fig-cap: "Group"', 'fig-subcap: ["A", "B"]'], ["png", "html"]),
 "j06_subcap_nocap": (['label: fig-g', 'fig-subcap: ["A", "B"]'], ["png", "png"]),
 "j07_fewer":        (['label: fig-g', 'fig-cap: "Group"', 'fig-subcap: ["A", "B"]'], ["png", "png", "png"]),
 "j08_true":         (['label: fig-g', 'fig-cap: "Group"', 'fig-subcap: true'], ["png", "png"]),
 "j09_oneplot":      (['label: fig-g', 'fig-cap: "Group"', 'fig-subcap: ["A"]'], ["png"]),
 "j10_unlabeled":    (['fig-cap: "Group"', 'fig-subcap: ["A", "B"]'], ["png", "png"]),
 "j11_more":         (['label: fig-g', 'fig-cap: "Group"', 'fig-subcap: ["A", "B", "C"]'], ["png", "png"]),
}
for name, (opts, kinds) in cases.items():
    json.dump(nb(name, [code(opts, kinds)] + AFTER), open(os.path.join(out, name + ".ipynb"), "w"), indent=1)

# knitr documents
def knitr(name, chunks):
    body = "---\ntitle: %s\nformat: html\nengine: knitr\n---\n\n" % name
    for opts, code_ in chunks:
        body += "```{r}\n" + "".join("#| %s\n" % o for o in opts + ["echo: false"]) + code_ + "\n```\n\n"
    body += "Refs: @fig-g, @fig-g-1, @fig-g-2, @fig-after.\n"
    open(os.path.join(out, name + ".qmd"), "w").write(body)

AFT = (['label: fig-after', 'fig-cap: "After"'], "plot(1:3)")
P2 = "plot(1:3)\nplot(3:1)"
knitr("k01_group",        [(['label: fig-g', 'fig-cap: "Group"', 'fig-subcap: ["A", "B"]'], P2), AFT])
knitr("k02_nosubcap_cap", [(['label: fig-g', 'fig-cap: "Cap"'], P2), AFT])
knitr("k03_caplist",      [(['label: fig-g', 'fig-cap: ["C1", "C2"]'], P2), AFT])
knitr("k04_oneplot",      [(['label: fig-g', 'fig-cap: "Group"', 'fig-subcap: ["A"]'], "plot(1:3)"), AFT])
knitr("k05_unlabeled",    [(['fig-cap: "Group"', 'fig-subcap: ["A", "B"]'], P2), AFT])
knitr("k06_fewer",        [(['label: fig-g', 'fig-cap: "Group"', 'fig-subcap: ["A", "B"]'], P2 + "\nplot(2:4)"), AFT])
print(sorted(os.listdir(out)))
