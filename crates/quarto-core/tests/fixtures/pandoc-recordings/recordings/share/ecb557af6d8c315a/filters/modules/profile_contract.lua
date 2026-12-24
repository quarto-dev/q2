-- profile_contract.lua
--
-- The schema of the host contract, which CONTRACT.md describes. The loader
-- validates a host profile against it. A change here needs a change to
-- profile_contract.lock: run scripts/gen-host-lock.
--
-- `api_version` goes up only for a breaking change. An addition with a default
-- does not change it.

return {
  api_version = 1,

  -- the keys a profile may return
  profile_keys = { "api_version", "register", "excluded", "assembly", "modes", "services" },

  -- the fields of one row of the profile's `excluded` table
  excluded_keys = { "status", "reason", "gate", "when", "formats", "owner", "revisit" },
  excluded_statuses = { "inert", "dropped" },

  -- The order in which the filter list runs: the segments between the entry
  -- points for user filters. A profile composes segments, never their order.
  running_order = {
    { marker = "pre-ast" },
    "init",
    "shim",
    "normalize",
    { marker = "post-ast" },
    { marker = "pre-quarto" },
    "pre",
    "crossref",
    { marker = "post-quarto" },
    { marker = "pre-render" },
    "layout",
    "post",
    { marker = "post-render" },
    { marker = "pre-finalize" },
    "finalize",
    { marker = "post-finalize" },
  },

  -- The order in which the segments' filters are constructed, which is not the
  -- order in which they run. A constructor may read state that an earlier one
  -- set. `shim` holds only what a profile registers.
  construction_order = {
    "init", "normalize", "pre", "post", "finalize", "layout", "crossref"
  },

  modes = {
    -- who numbers cross-references: Quarto's filters, the host, or nobody
    crossref_numbering = {
      values = { "internal", "external", "off" },
      default = "internal",
    },
  },

  services = {
    inline_css = { signature = "inline_css(html: string) -> string" },
  },

  -- Entries that others depend on, in Quarto's default order. A profile names
  -- each exactly once and keeps this order.
  required = {
    -- sets the active filters, the includes and the crossref options
    "init-quarto-meta-init",
    -- reads the metadata that conditional content tests
    "init-quarto-custom-meta-init",
    -- removes `quarto_pandoc_reader_opts` from the metadata
    "normalize-capture-reader-state",
    -- fills `flags`; without it every gated entry is skipped
    "flags",
  },

  -- Rows `{ before, after, why }` of registry names: `before` runs before
  -- `after` in every list that holds both.
  ordering = {
    { before = "flags", after = "pre-shortcodes-filter", why = "flags gates it" },
    { before = "flags", after = "pre-contents-shortcode-filter", why = "flags gates it" },
    { before = "flags", after = "strip-notes-from-hidden", why = "flags gates it" },
    { before = "flags", after = "pre-llms-conditional-content", why = "flags gates it" },
    { before = "flags", after = "pre-combined-hidden/hidden", why = "flags gates it" },
    { before = "flags", after = "pre-table-captions", why = "flags gates it" },
    { before = "flags", after = "pre-llms-save-code-annotations", why = "flags gates it" },
    { before = "flags", after = "pre-code-annotations", why = "flags gates it" },
    { before = "flags", after = "pre-unroll-cell-outputs", why = "flags gates it" },
    { before = "flags", after = "pre-scope-resolution", why = "flags gates it" },
    { before = "flags", after = "pre-font-fallback", why = "flags gates it" },
    { before = "flags", after = "post-cell-cleanup", why = "flags gates it" },
    { before = "flags", after = "post-choose-cell_renderings", why = "flags gates it" },
    { before = "flags", after = "post-landscape-div", why = "flags gates it" },
    { before = "flags", after = "layout-lightbox", why = "flags gates it" },
    { before = "flags", after = "post-render-pandoc3-figure", why = "flags gates it" },
    { before = "flags", after = "crossref-preprocessTheorems", why = "flags gates it" },
    { before = "flags", after = "crossref-resolveRefs", why = "flags gates it" },

    { before = "init-quarto-meta-init", after = "crossref-preprocess-floats",
      why = "sets the crossref options" },
    { before = "init-quarto-meta-init", after = "crossref-preprocessTheorems",
      why = "sets the crossref options" },
    { before = "init-quarto-meta-init", after = "crossref-combineFilters/crossref_figures",
      why = "sets the crossref options" },
    { before = "init-quarto-meta-init", after = "crossref-resolveRefs",
      why = "sets the crossref options" },
    { before = "init-quarto-meta-init", after = "crossref-crossrefMetaInject",
      why = "sets the crossref options" },

    { before = "normalize-combined-1/parse_extended_nodes", after = "post-render_extended_nodes",
      why = "creates the custom nodes it renders" },
    { before = "normalize-combined-1/parse_extended_nodes", after = "pre-combined-hidden/hidden",
      why = "writes flags.has_conditional_content" },
    { before = "normalize-combined-1/parse_extended_nodes",
      after = "pre-combined-hidden/content_hidden",
      why = "writes flags.has_conditional_content" },
    { before = "normalize-combined-1/parse_extended_nodes",
      after = "pre-llms-conditional-content",
      why = "writes flags.has_conditional_content" },
    { before = "astpipeline-process-tables", after = "pre-scope-resolution",
      why = "writes flags.has_tables" },
    { before = "crossref-preprocess-floats", after = "crossref-combineFilters/crossref_figures",
      why = "writes parent_id and has_subfloats" },
  },

  -- What a host's own filters may rely on inside the shared code.
  internals = {
    -- global functions, with the number of parameters they declare
    functions = {
      refPrefix = 2,
      refNumberOption = 2,
      subrefNumber = 1,
      refHyperlink = 0,
      refDelim = 0,
      crossrefOption = 2,
      nbspString = 0,
      renderEquation = 4,
      indexAddEntry = 5,
    },
    -- names that exist, and the file that defines each
    names = {
      ["crossref.categories.by_ref_type"] = "filters/mainstateinit.lua",
      ["crossref.using_theorems"] = "filters/mainstateinit.lua",
      ["crossref.maxHeading"] = "filters/crossref/options.lua",
      ["_quarto.ast.add_handler"] = "filters/ast/customnodes.lua",
      ["_quarto.format.isTypstOutput"] = "pandoc/datadir/_format.lua",
    },
  },

  -- BEGIN PARAMS (scripts/gen-host-lock writes this table)
  params = {
    { key = "*-align", family = true },
    { key = "active-filters" },
    { key = "adaptive-text-highlighting", default = "false" },
    { key = "brand" },
    { key = "brand-mode" },
    { key = "callout-*-title", family = true },
    { key = "citation-location", default = "'document'" },
    { key = "cite-method" },
    { key = "cites-index-file" },
    { key = "clear-cell-options", default = "false" },
    { key = "clear-hidden-classes", default = "\"none\"" },
    { key = "code-annotations" },
    { key = "code-fold" },
    { key = "code-line-numbers", default = "false" },
    { key = "code-summary" },
    { key = "crossref-*-prefix", family = true },
    { key = "crossref-*-title", family = true },
    { key = "crossref-index-file" },
    { key = "crossref-input-type", default = "\"md\"" },
    { key = "crossref-resolve-refs", default = "true" },
    { key = "css-property-processing", default = "'translate'" },
    { key = "custom-writer" },
    { key = "dashboard", default = "{}" },
    { key = "draft-mode" },
    { key = "drafts" },
    { key = "enable-crossref", default = "true" },
    { key = "environment-*-title", family = true },
    { key = "execution-engine" },
    { key = "fig-align" },
    { key = "fig-env" },
    { key = "fig-pos" },
    { key = "fig-responsive", default = "false" },
    { key = "format-identifier", default = "{}" },
    { key = "has-bootstrap", default = "false" },
    { key = "has-resource-path", default = "false" },
    { key = "header-includes" },
    { key = "html-math-method", default = "nil" },
    { key = "html-pre-tag-processing" },
    { key = "html-table-processing" },
    { key = "icon-*", default = "nil", family = true },
    { key = "include-after" },
    { key = "include-after-body" },
    { key = "include-before" },
    { key = "include-before-body" },
    { key = "include-in-header" },
    { key = "ipynb-title-block" },
    { key = "is-shiny-python", default = "false" },
    { key = "keep-hidden", default = "false" },
    { key = "language" },
    { key = "listings", default = "false" },
    { key = "llms-txt", default = "false" },
    { key = "logo" },
    { key = "lua-profiler-output", default = "false" },
    { key = "manuscript-url" },
    { key = "mediabag-dir", default = "nil" },
    { key = "notebook-context", default = "{}" },
    { key = "notebook-links" },
    { key = "number-depth", default = "6" },
    { key = "number-offset" },
    { key = "number-sections", default = "false" },
    { key = "ojs", default = "false" },
    { key = "output-divs", default = "true" },
    { key = "output-location" },
    { key = "page-width", default = "nil" },
    { key = "pdf-engine", default = "'pdflatex'" },
    { key = "produce-source-notebook", default = "false" },
    { key = "project-offset", default = "nil" },
    { key = "project-output-dir", default = "\"\"" },
    { key = "quarto-cli-path", default = "nil" },
    { key = "quarto-custom-format", default = "\"\"" },
    { key = "quarto-environment", default = "nil" },
    { key = "quarto-filters" },
    { key = "quarto-source", default = "\"\"" },
    { key = "quarto-version", default = "'unknown'" },
    { key = "quarto_profile", default = "{}" },
    { key = "reference-location", default = "'document'" },
    { key = "refs-target-identifier" },
    { key = "remove-hidden", default = "\"none\"" },
    { key = "results-file" },
    { key = "shiny-python-exec" },
    { key = "shortcodes", default = "{}" },
    { key = "single-file-book", default = "false" },
    { key = "tbl-colwidths", default = "true" },
    { key = "text-highlighting", default = "false" },
    { key = "toc-title-document", default = "\"Table of contents\"" },
    { key = "typst-available-fonts" },
    { key = "typst-root-dir", default = "nil" },
    { key = "unroll-markdown-cells", default = "false" },
    { key = "use-asciidoc-native-cites" },
    { key = "user-defined-from" },
  },
  -- END PARAMS
}
