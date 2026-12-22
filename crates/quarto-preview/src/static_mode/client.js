// q2 preview --static: the browser side of the reload channel.
// Injected inline into every served HTML page, and loaded as an external script by the pdf.js
// viewer page, whose CSP (script-src and style-src 'self') blocks inline scripts and
// style attributes set from script; styles are therefore applied through the CSSOM (cssText on
// the element's style object), which the CSP allows (see server.rs). Plain
// script, no framework: it opens an EventSource on the server's SSE
// endpoint, shows a small status badge while a render runs, shows the
// diagnostics when one fails, and reloads or navigates when outputs
// change. Must never contain the closing script tag literally, since
// it is embedded inside one.
(function () {
  "use strict";
  if (window.__q2PreviewStatic) {
    return;
  }
  window.__q2PreviewStatic = true;

  var BADGE_ID = "q2-preview-static-badge";
  var PANEL_ID = "q2-preview-static-panel";

  // The site root, as a URL. The server writes the relative way back to
  // it from this page (`./`, `../`, ...) into data-q2-root, so every URL
  // below resolves under whatever prefix a path-stripping proxy put in
  // front of the server (/p/<token>/, /user/<name>/proxy/<port>/, ...).
  var script = document.currentScript;
  var ROOT = new URL(
    (script && script.getAttribute("data-q2-root")) || "/",
    window.location.href
  );

  // The URL of a root-relative site path ("/a.html" or "a.html").
  function siteUrl(path) {
    return new URL(path.replace(/^\//, ""), ROOT);
  }

  function setCss(el, css) {
    var st = el.style;
    st.cssText = css;
  }

  function byId(id) {
    return document.getElementById(id);
  }

  function ensureBadge() {
    var el = byId(BADGE_ID);
    if (el) {
      return el;
    }
    el = document.createElement("div");
    el.id = BADGE_ID;
    setCss(el,
      "position:fixed;right:12px;bottom:12px;z-index:2147483646;" +
        "padding:6px 10px;border-radius:6px;font:13px/1.4 system-ui,sans-serif;" +
        "background:#1f2937;color:#f9fafb;box-shadow:0 2px 8px #00000055;display:none;"
    );
    document.body.appendChild(el);
    return el;
  }

  function showBadge(text) {
    var el = ensureBadge();
    el.textContent = text;
    el.style.display = "block";
  }

  function hideBadge() {
    var el = byId(BADGE_ID);
    if (el) {
      el.style.display = "none";
    }
  }

  function hidePanel() {
    var el = byId(PANEL_ID);
    if (el) {
      el.parentNode.removeChild(el);
    }
  }

  function showPanel(title, text) {
    hidePanel();
    var panel = document.createElement("div");
    panel.id = PANEL_ID;
    setCss(panel,
      "position:fixed;left:12px;right:12px;bottom:12px;max-height:60vh;z-index:2147483647;" +
        "overflow:auto;border-radius:8px;background:#111827;color:#f9fafb;" +
        "font:13px/1.45 ui-monospace,SFMono-Regular,Menlo,monospace;" +
        "box-shadow:0 4px 16px #00000088;"
    );
    var head = document.createElement("div");
    setCss(head,
      "display:flex;align-items:center;justify-content:space-between;" +
        "padding:8px 12px;background:#7f1d1d;font-family:system-ui,sans-serif;font-weight:600;"
    );
    var label = document.createElement("span");
    label.textContent = title;
    var close = document.createElement("button");
    close.textContent = "Dismiss";
    setCss(close,
      "border:0;border-radius:4px;padding:4px 8px;background:#f9fafb;color:#111827;cursor:pointer;font:inherit;"
    );
    close.addEventListener("click", hidePanel);
    head.appendChild(label);
    head.appendChild(close);
    var pre = document.createElement("pre");
    setCss(pre, "margin:0;padding:12px;white-space:pre-wrap;word-break:break-word;");
    pre.textContent = text;
    panel.appendChild(head);
    panel.appendChild(pre);
    document.body.appendChild(panel);
  }

  function normalizePath(p) {
    return p.replace(/index\.html$/, "");
  }

  // On the pdf.js viewer the page being shown is the PDF in ?file=, not the viewer's own URL.
  // Kept as one literal (server.rs pins it against VIEWER_PATH).
  var VIEWER_PATH = "__q2-preview/pdfjs/web/viewer.html";
  function shownPath() {
    if (window.location.pathname === siteUrl(VIEWER_PATH).pathname) {
      var m = /[?&]file=([^&#]*)/.exec(window.location.search);
      if (m) {
        try {
          // pdf.js resolves ?file= against the viewer page's own URL.
          return new URL(decodeURIComponent(m[1]), window.location.href).pathname;
        } catch (err) {
          return window.location.pathname;
        }
      }
    }
    return window.location.pathname;
  }

  function parse(e) {
    try {
      return JSON.parse(e.data);
    } catch (err) {
      return {};
    }
  }

  // Kept as one literal so the served HTML names its endpoint verbatim
  // (server.rs pins it against EVENTS_PATH).
  var source = new EventSource(siteUrl("__q2-preview/events").href);
  var wasOpen = false;

  source.addEventListener("open", function () {
    // A second "open" means the server went away and came back
    // (EventSource reconnects by itself); whatever it rendered in the
    // meantime is newer than this page.
    if (wasOpen) {
      window.location.reload();
    }
    wasOpen = true;
  });

  source.addEventListener("render-start", function () {
    showBadge("Rendering…");
  });

  source.addEventListener("render-stop", function (e) {
    var d = parse(e);
    hideBadge();
    if (d.ok) {
      hidePanel();
    } else {
      var n = d.errors || 0;
      var title = "Render failed (" + n + (n === 1 ? " error)" : " errors)");
      showPanel(title, d.text || "No diagnostics were reported.");
    }
  });

  // The website search index was replaced on disk. The page's search
  // script (quarto-search.js) listens for this and drops the Pagefind
  // instance it loaded from the old index. A page without search
  // ignores it.
  source.addEventListener("search-index", function () {
    window.dispatchEvent(new CustomEvent("quarto:search-index-changed"));
  });

  source.addEventListener("reload", function (e) {
    var d = parse(e);
    // A root-relative output path such as /posts/foo.html: re-anchor it
    // on the site root before comparing or navigating.
    var target = d.target ? siteUrl(d.target) : null;
    if (target && normalizePath(target.pathname) !== normalizePath(shownPath())) {
      window.location.replace(target.href);
    } else {
      window.location.reload();
    }
  });
})();
