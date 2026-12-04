"""Display logic for the feature-format matrix page (index.qmd).

The page is a pure view of features.json. Rules, all computed here:
  * a node with its own `cells` uses them; otherwise its level in a format is
    rolled up from its children: ignoring `-`, `L` and `?` (no data), the mean score
    (D=1, P=.5, N=0) gives D at >=0.75, N at 0, else P; all `-` -> `-`;
  * a format listed in a node's `na` is `-` for the node and everything below;
  * the percent row counts only top-level features, a partial as half, n/a excluded
    (the same rule as Andrew's charts; `L`, planned for 2.1, is excluded too).
Nesting depth is unlimited.
"""
import html, json, pathlib

ICON = {"D": "✅", "P": "◐", "N": "☐", "-": "–", "?": "☐", "L": "2.1"}
LABEL = {"D": "done and tested", "P": "partial", "N": "not yet", "-": "not applicable", "?": "no data (counts as not yet)", "L": "planned for 2.1"}


def load(path="features.json"):
    return json.loads(pathlib.Path(path).read_text())


def levels(node, fmt_ids, inherited_na=()):
    """Return {format id: level} for `node`, resolving roll-ups; cache on node['_lv']."""
    na = set(inherited_na) | set(node.get("na", []))
    kids = node.get("children", [])
    for k in kids:
        levels(k, fmt_ids, na)
    out = {}
    for f in fmt_ids:
        if f in na:
            out[f] = "-"
        elif "cells" in node and f in node["cells"]:
            out[f] = node["cells"][f]["level"]
        elif kids:
            v = [k["_lv"][f] for k in kids if k["_lv"][f] not in ("-", "?", "L")]
            if not v:
                out[f] = "?" if any(k["_lv"][f] == "?" for k in kids) else "-"
            else:  # mean score, D=1 P=.5 N=0: >=0.75 -> D, 0 -> N, else P
                m = sum({"D": 1, "P": 0.5, "N": 0}[x] for x in v) / len(v)
                out[f] = "D" if m >= 0.75 else "N" if m == 0 else "P"
        else:
            out[f] = "?"  # no data for this format: ignored by roll-ups, shown as not yet
    node["_lv"] = out
    return out


def percent(features, f):
    v = [n["_lv"][f] for n in features if n["_lv"][f] not in ("-", "L")]
    return round(100 * (v.count("D") + 0.5 * v.count("P")) / len(v)) if v else None


def _title(node, f):
    c = node.get("cells", {}).get(f)
    return html.escape(f"{LABEL[node['_lv'][f]]}" + (f" — {c['note']} [{c['basis']}]" if c and c.get("note") else ""))


def _rows(node, fmt_ids, depth, parent, out, counter):
    counter[0] += 1
    rid = f"r{counter[0]}"
    kids = node.get("children", [])
    tds = "".join(f'<td title="{_title(node, f)}">{ICON[node["_lv"][f]]}</td>' for f in fmt_ids)
    tg = '<span class="tg">▸</span>' if kids else '<span class="tg"></span>'
    hidden = " hidden" if depth else ""
    cls = "grp" if kids else "leaf"
    out.append(f'<tr class="{cls}" data-id="{rid}" data-parent="{parent or ""}" data-depth="{depth}"{hidden}>'
               f'<td class="lbl" style="padding-left:{0.6 + 1.4 * depth}em">{tg}{html.escape(node["label"])}</td>{tds}</tr>')
    for k in kids:
        _rows(k, fmt_ids, depth + 1, rid, out, counter)


STYLE = """
<style>
#ffrm { border-collapse: collapse; margin: 1em 0; }
#ffrm th, #ffrm td { padding: 3px 9px; text-align: center; border-bottom: 1px solid #ddd; }
#ffrm td.lbl { text-align: left; white-space: nowrap; }
#ffrm tr.grp { cursor: pointer; }
#ffrm tr[data-depth="0"] { font-weight: 600; }
#ffrm tr[data-depth="1"], #ffrm tr[data-depth="2"] { font-weight: 400; color: #444; }
#ffrm .tg { display: inline-block; width: 1.1em; }
#ffrm tfoot th { border-top: 2px solid #999; }
</style>
"""
SCRIPT = """
<script>
(function () {
  var t = document.getElementById('ffrm');
  function setOpen(tr, open) {
    tr.classList.toggle('open', open);
    var g = tr.querySelector('.tg'); if (g) g.textContent = open ? '▾' : '▸';
    t.querySelectorAll('tr[data-parent="' + tr.dataset.id + '"]').forEach(function (k) {
      k.hidden = !open;
      if (!open && k.classList.contains('grp')) setOpen(k, false);
    });
  }
  t.querySelectorAll('tr.grp').forEach(function (tr) {
    tr.addEventListener('click', function () { setOpen(tr, !tr.classList.contains('open')); });
  });
})();
</script>
"""


def table_html(data):
    fmts = data["meta"]["formats"]
    ids = [f["id"] for f in fmts]
    feats = data["features"]
    for n in feats:
        levels(n, ids)
    rows, counter = [], [0]
    for n in feats:
        _rows(n, ids, 0, None, rows, counter)
    head = "".join(f"<th>{html.escape(f['label'])}</th>" for f in fmts)
    pct = "".join(f"<th>{percent(feats, f)}%</th>" if percent(feats, f) is not None else "<th>–</th>" for f in ids)
    legend = " · ".join(f"{ICON[k]} {v}" for k, v in data["meta"]["levels"].items())
    return (f'{STYLE}<p><small>{legend}. Click a row to expand; hover a cell for its basis.</small></p>'
            f'<table id="ffrm"><thead><tr><th></th>{head}</tr></thead><tbody>{"".join(rows)}</tbody>'
            f'<tfoot><tr><th>Percent (partial counts half)</th>{pct}</tr></tfoot></table>{SCRIPT}')


def compare_rows(data, date):
    """Top-level cells where the current level differs from Andrew's baseline of `date`."""
    ids = [f["id"] for f in data["meta"]["formats"]]
    out = []
    for n in data["features"]:
        for f in ids:
            b = n.get("baselines", {}).get(date, {}).get(f)
            if b is not None and b != n["_lv"][f]:
                out.append((n["label"], f, b, n["_lv"][f]))
    return out


def compare_html(data):
    ids = [f["id"] for f in data["meta"]["formats"]]
    dates = sorted({d for n in data["features"] for d in n.get("baselines", {})}, reverse=True)
    out = []
    for date in dates:
        rows = compare_rows(data, date)
        total = sum(1 for n in data["features"] for f in ids if f in n.get("baselines", {}).get(date, {}))
        body = "".join(f"<tr><td style='text-align:left'>{html.escape(a)}</td><td>{b}</td><td>{ICON[c]} {c}</td><td>{ICON[d]} {d}</td></tr>"
                       for a, b, c, d in rows)
        out.append(f"<h3>Baseline {date}</h3><p>{total - len(rows)} of {total} top-level cells match.</p>"
                   f"<details><summary>Show the {len(rows)} differences</summary><table class='table'><thead><tr><th>Feature</th><th>Format</th><th>Baseline</th><th>Now</th></tr></thead><tbody>{body}</tbody></table></details>")
    return "".join(out)
