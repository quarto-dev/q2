-- quarto-host-profile.lua
--
-- q2's host profile: which entries of the shared filters run, the modes they
-- run under, and q2's wire-format shim. quarto-pandoc-resources' CONTRACT.md
-- describes the profile; dev-docs/filter-host.md describes how to change this
-- one. The loader reads this file by path, never with require.

local modules_dir = (PANDOC_SCRIPT_FILE:match("(.*[/\\])") or "./") .. "modules/"

-- generated from the pruning ledger by `cargo xtask gen-excluded`
local excluded = assert(loadfile(modules_dir .. "quarto-host-excluded.lua"))()

local function crossref_numbering()
  if param("crossref-numbering", "quarto") == "external" then
    return "external"
  end
  return param("enable-crossref", true) and "internal" or "off"
end

-- Every entry q2 runs, by segment, in the shared repo's order. An entry that a
-- later release adds does not run until it is named here. An entry excluded
-- for every render is not named; one excluded for some `formats` or under a
-- `when` parameter is named, and `assembly` leaves it out.
local segments = {
  init = {
    "init-quarto-meta-init",
    "init-quarto-custom-meta-init",
    "init-metadata-resource-refs/file_metadata",
    "init-metadata-resource-refs/resource_refs_image",
    "init-metadata-resource-refs/resource_refs_raw",
    "init-knitr-syntax-fixup",
  },
  normalize = {
    "normalize-draft",
    "normalize/authors",
    "normalize/citation",
    "normalize/license",
    "normalize/subtitle-inlines",
    "normalize/jats-tags",
    "normalize/shortcodes",
    "normalize-capture-reader-state",
    "astpipeline-process-list-tables",
    "astpipeline-process-definition-lists",
    "astpipeline-process-tables",
    "normalize-combined-1/extract_latex_quartomarkdown_commands",
    "normalize-combined-1/forward_cell_subcaps",
    "normalize-combined-1/parse_extended_nodes",
    "normalize-combined-1/code_filename",
    "normalize-combined-1/normalize_fixup_data_uri_image_extension",
    "normalize-combined-1/fenced_div_warning",
    "normalize-combine-2/parse_md_in_html_rawblocks",
    "normalize-combine-2/parse_floatreftargets",
    "normalize-combine-2/parse_blockreftargets",
  },
  pre = {
    "flags",
    "pre-server-shiny",
    "pre-read-options-again",
    "pre-bibliography-formats",
    "pre-contents-shortcode-filter",
    "strip-notes-from-hidden",
    "pre-llms-conditional-content",
    "pre-combined-hidden/hidden",
    "pre-combined-hidden/content_hidden",
    "pre-table-captions",
    "pre-llms-save-code-annotations",
    "pre-code-annotations",
    "pre-code-annotations-meta",
    "pre-unroll-cell-outputs",
    "pre-output-location",
    "pre-scope-resolution",
    "pre-combined-figures-theorems-etc/file_metadata",
    "pre-combined-figures-theorems-etc/index_book_file_targets",
    "pre-combined-figures-theorems-etc/book_numbering",
    "pre-combined-figures-theorems-etc/include_paths",
    "pre-combined-figures-theorems-etc/resource_files",
    "pre-combined-figures-theorems-etc/quarto_pre_figures",
    "pre-combined-figures-theorems-etc/quarto_pre_theorems",
    "pre-combined-figures-theorems-etc/docx_callout_and_table_fixup",
    "pre-combined-figures-theorems-etc/engine_escape",
    "pre-combined-figures-theorems-etc/line_numbers",
    "pre-combined-figures-theorems-etc/bootstrap_panel_input",
    "pre-combined-figures-theorems-etc/bootstrap_panel_layout",
    "pre-combined-figures-theorems-etc/bootstrap_panel_sidebar",
    "pre-combined-figures-theorems-etc/table_respecify_gt_css",
    "pre-combined-figures-theorems-etc/table_classes",
    "pre-combined-figures-theorems-etc/input_traits",
    "pre-combined-figures-theorems-etc/resolve_book_file_targets",
    "pre-combined-figures-theorems-etc/project_paths",
    "pre-font-fallback",
    "pre-quarto-pre-meta-inject",
    "pre-citation-title",
    "pre-write-results",
  },
  crossref = {
    "crossref-preprocess-floats",
    "crossref-preprocessTheorems",
    "crossref-combineFilters/file_metadata",
    "crossref-combineFilters/qmd",
    "crossref-combineFilters/sections",
    "crossref-combineFilters/crossref_figures",
    "crossref-combineFilters/equations",
    "crossref-combineFilters/crossref_theorems",
    "crossref-combineFilters/crossref_callouts",
    "crossref-resolveRefs",
    "crossref-crossrefMetaInject",
    "crossref-writeIndex",
  },
  layout = {
    "manuscript filtering",
    "manuscript filtering unroll",
    "layout-lightbox",
    "layout-columns-preprocess",
    "layout-columns",
    "layout-cites-preprocess",
    "layout-cites",
    "layout-panels",
    "post-fold-code-and-lift-codeblocks-from-floats",
  },
  post = {
    "post-cell-cleanup",
    "post-combined-cites-bibliography/indexCites",
    "post-combined-cites-bibliography/bibliography",
    "post-choose-cell_renderings",
    "post-landscape-div",
    "post-ipynb",
    "post-figureCleanupCombined/latexDiv",
    "post-figureCleanupCombined/responsive",
    "post-figureCleanupCombined/quartoBook",
    "post-figureCleanupCombined/reveal",
    "post-figureCleanupCombined/tikz",
    "post-figureCleanupCombined/pdfImages",
    "post-figureCleanupCombined/delink",
    "post-figureCleanupCombined/figCleanup",
    "post-figureCleanupCombined/responsive_table",
    "post-postMetaInject",
    "post-render-jats",
    "post-render-jats-subarticle",
    "post-code-options",
    "post-render-asciidoc",
    "post-render-latex",
    "post-render-typst",
    "post-render-dashboard",
    "post-ojs",
    "post-render-pandoc3-figure",
    "post-render_extended_nodes",
    "layout-meta-inject-latex-packages",
    "post-render-latex-fixups",
    "post-render-docx-fixups",
    "post-render-html-fixups",
    "post-render-ipynb-fixups",
    "post-render-typst-fixups",
    "post-render-typst-css-to-props",
    "post-render-typst-brand-yaml",
    "post-render-gfm-fixups",
    "post-render-hugo-fixups",
    "post-render-email",
    "post-render-pptx-fixups",
    "post-render-revealjs-fixups",
  },
  finalize = {
    "finalize-combined/file_metadata",
    "finalize-combined/mediabag_filter",
    "finalize-combined/inject_vault_content_into_rawlatex",
    "finalize-bookCleanup",
    "finalize-cites",
    "finalize-metaCleanup",
    "finalize-dependencies",
    "finalize-combined-1",
    "finalize-section-ids",
    "finalize-wrapped-writer",
  },
}

-- Move the rules of the HTML's <style> blocks onto the elements they match,
-- through the q2 binary's hidden `call inline-css`. The shared default runs
-- Quarto 1's juice script, which q2 does not ship. There is no size limit on
-- the round trip, so data URIs pass through.
local function inline_css(html)
  local cli_path = quarto.config.cli_path()
  if cli_path == nil then
    -- not running under the q2 binary (in-process callers): leave as is
    return html
  end
  local ok, content = pcall(pandoc.pipe, cli_path, { "call", "inline-css" }, html)
  if not ok then
    quarto.log.error("Inlining CSS failed: " .. tostring(content))
    return html
  end
  return content
end

local function excluded_here(name, ctx)
  local row = excluded[name]
  if row == nil then return false end
  if row.when then
    return ctx.param(row.when.param) and true or false
  end
  if row.formats then
    local identifier = ctx.param("format-identifier", {})
    local base = identifier["base-format"] or ctx.FORMAT
    for _, format in ipairs(row.formats) do
      if format == base then return true end
    end
  end
  return false
end

return {
  api_version = 1,

  register = function(host)
    -- a test may define a stand-in group before loading the profile
    if not quarto_pandoc_shim_filters then
      assert(loadfile(modules_dir .. "../quarto2-shim.lua"))()
    end
    host.add_segment("shim", quarto_pandoc_shim_filters)
  end,

  excluded = excluded,

  services = { inline_css = inline_css },

  assembly = function(ctx)
    local mode = ctx.mode.crossref_numbering
    assert(not (mode == "external"
        and (ctx.format.isLatexOutput() or ctx.format.isTypstOutput())),
      "quarto-host-profile: crossref-numbering: external is not currently supported for "
        .. tostring(ctx.FORMAT) .. " output")

    local assembly = { shim = {} }
    for _, spec in ipairs(quarto_pandoc_shim_filters) do
      table.insert(assembly.shim, spec.name)
    end
    for segment, names in pairs(segments) do
      -- q2 numbers cross-references itself for the external formats
      if segment ~= "crossref" or mode == "internal" then
        local kept = {}
        for _, name in ipairs(names) do
          if not excluded_here(name, ctx) then
            table.insert(kept, name)
          end
        end
        assembly[segment] = kept
      end
    end
    return assembly
  end,

  modes = { crossref_numbering = crossref_numbering() },
}
