-- default_groups.lua
--
-- Quarto's own filter list, as specs grouped into segments (see
-- filter_registry.lua). The functions the specs name are globals of the files
-- main.lua imports, and are called only when the loader builds the list.

local function entry(name, make, extra)
  local spec = { name = name, make = make, traverser = 'jog' }
  for k, v in pairs(extra or {}) do spec[k] = v end
  return spec
end

local function member(name, make)
  return { name = name, make = make }
end

local function bundle(name, members, extra)
  local spec = { name = name, members = members, combine = combineFilters, traverser = 'jog' }
  for k, v in pairs(extra or {}) do spec[k] = v end
  return spec
end

local function init_filters()
  return {
    { name = "init-quarto-meta-init", make = function() return quarto_meta_init() end },
    { name = "init-quarto-custom-meta-init", make = function()
      return {
        Meta = function(meta)
          content_hidden_meta(meta)
        end
      }
    end },
    -- FIXME this could probably be moved into the next combineFilters below,
    -- in quartoNormalize
    { name = "init-metadata-resource-refs",
      combine = combineFilters,
      members = {
        member("file_metadata", function() return file_metadata() end),
        member("resource_refs_image", function() return resource_refs_image() end),
        member("resource_refs_raw", function() return resource_refs_raw() end),
      }
    },
    { name = "init-knitr-syntax-fixup", make = function()
      return filterIf(
        -- only do those fix-up when we know computation engine was knitr
        function() return param("execution-engine") == "knitr" end,
        knitr_fixup()
      )
    end },
  }
end

-- v1.4 change: quartoNormalize is responsible for producing a
-- "normalized" document that is ready for quarto-pre, etc.
-- notably, user filters will run on the normalized document and
-- see a "Quarto AST". For example, Figure nodes are no longer
-- going to be present, and will instead be represented by
-- our custom AST infrastructure (FloatRefTarget specifically).
local function normalize_filters()
  local specs = {
    entry("normalize-draft", function() return normalize_draft() end),
    { name = "normalize",
      members = normalize_steps(),
      combine = function(steps)
        return normalize_when_active(normalize_filter(steps))
      end,
      traverser = 'jog',
    },
    entry("normalize-capture-reader-state", function() return normalize_capture_reader_state() end),
  }
  for _, spec in ipairs(quarto_ast_pipeline_specs()) do
    table.insert(specs, spec)
  end
  return specs
end

local function pre_filters()
  return {
    -- quarto-pre
    entry("flags", function() return compute_flags() end, { plural = true }),

    entry("pre-server-shiny", function() return server_shiny() end),

    -- https://github.com/quarto-dev/quarto-cli/issues/5031
    -- recompute options object in case user filters have changed meta
    -- this will need to change in the future; users will have to indicate
    -- when they mutate options
    entry("pre-read-options-again", function() return init_options() end),

    entry("pre-bibliography-formats", function() return bibliography_formats() end),

    entry("pre-shortcodes-filter", function() return shortcodes_filter() end,
      { flags = { "has_shortcodes" } }),

    entry("pre-contents-shortcode-filter", function() return contents_shortcode_filter() end,
      { flags = { "has_contents_shortcode" } }),

    entry("strip-notes-from-hidden", function() return strip_notes_from_hidden() end,
      { flags = { "has_notes" } }),

    entry("pre-llms-conditional-content", function()
      return filterIf(
        function() return param("llms-txt", false) end,
        llms_resolve_conditional_content()
      )
    end, { flags = { "has_conditional_content" } }),

    bundle("pre-combined-hidden", {
      member("hidden", function() return hidden() end),
      member("content_hidden", function() return content_hidden() end),
    }, { flags = { "has_hidden", "has_conditional_content" } }),

    entry("pre-table-captions", function() return table_captions() end,
      { flags = { "has_table_captions" } }),

    entry("pre-llms-save-code-annotations", function()
      return filterIf(
        function() return param("llms-txt", false) end,
        llms_save_code_annotations()
      )
    end, { flags = { "has_code_annotations" } }),

    entry("pre-code-annotations", function() return code_annotations() end,
      { flags = { "has_code_annotations" } }),

    entry("pre-code-annotations-meta", function() return code_meta() end),

    entry("pre-unroll-cell-outputs", function() return unroll_cell_outputs() end,
      { flags = { "needs_output_unrolling" } }),

    entry("pre-output-location", function() return output_location() end),

    entry("pre-scope-resolution", function() return resolve_scoped_elements() end,
      { flags = { "has_tables" } }),

    bundle("pre-combined-figures-theorems-etc", {
      member("file_metadata", function() return file_metadata() end),
      member("index_book_file_targets", function() return index_book_file_targets() end),
      member("book_numbering", function() return book_numbering() end),
      member("include_paths", function() return include_paths() end),
      member("resource_files", function() return resource_files() end),
      member("quarto_pre_figures", function() return quarto_pre_figures() end),
      member("quarto_pre_theorems", function() return quarto_pre_theorems() end),
      member("docx_callout_and_table_fixup", function() return docx_callout_and_table_fixup() end),
      member("engine_escape", function() return engine_escape() end),
      member("line_numbers", function() return line_numbers() end),
      member("bootstrap_panel_input", function() return bootstrap_panel_input() end),
      member("bootstrap_panel_layout", function() return bootstrap_panel_layout() end),
      member("bootstrap_panel_sidebar", function() return bootstrap_panel_sidebar() end),
      member("table_respecify_gt_css", function() return table_respecify_gt_css() end),
      -- table_colwidth
      member("table_classes", function() return table_classes() end),
      member("input_traits", function() return input_traits() end),
      member("resolve_book_file_targets", function() return resolve_book_file_targets() end),
      member("project_paths", function() return project_paths() end),
    }),

    entry("pre-font-fallback", function() return normalize_font_fallbacks() end,
      { flags = { "has_font_fallback" } }),
    entry("pre-quarto-pre-meta-inject", function() return quarto_pre_meta_inject() end),
    entry("pre-citation-title", function() return citation_title() end),
    entry("pre-write-results", function() return write_results() end),
  }
end

local function post_filters()
  return {
    entry("post-cell-cleanup", function() return cell_cleanup() end,
      { flags = { "has_output_cells" } }),
    bundle("post-combined-cites-bibliography", {
      member("indexCites", function() return indexCites() end),
      member("bibliography", function() return bibliography() end),
    }),
    { name = "post-choose-cell_renderings",
      make = function() return choose_cell_renderings() end,
      flags = { "has_renderings" },
    },
    entry("post-landscape-div", function() return landscape_div() end,
      { flags = { "has_landscape" } }),
    entry("post-ipynb", function() return ipynb() end, { plural = true }),
    bundle("post-figureCleanupCombined", {
      member("latexDiv", function() return latexDiv() end),
      member("responsive", function() return responsive() end),
      member("quartoBook", function() return quartoBook() end),
      member("reveal", function() return reveal() end),
      member("tikz", function() return tikz() end),
      member("pdfImages", function() return pdfImages() end),
      member("delink", function() return delink() end),
      member("figCleanup", function() return figCleanup() end),
      member("responsive_table", function() return responsive_table() end),
    }),
    entry("post-postMetaInject", function() return quartoPostMetaInject() end),
    entry("post-render-jats", function()
      return filterIf(
        function()
          return quarto_global_state.active_filters.jats_subarticle == nil or
            not quarto_global_state.active_filters.jats_subarticle
        end,
        jats()
      )
    end),
    entry("post-render-jats-subarticle", function()
      return filterIf(
        function()
          return quarto_global_state.active_filters.jats_subarticle ~= nil and
            quarto_global_state.active_filters.jats_subarticle
        end,
        jatsSubarticle()
      )
    end),
    entry("post-code-options", function()
      return filterIf(
        function() return param("clear-cell-options", false) == true end,
        removeCodeOptions()
      )
    end),

    -- format-specific rendering
    entry("post-render-asciidoc", function() return render_asciidoc() end),
    entry("post-render-latex", function() return render_latex() end),
    entry("post-render-typst", function() return render_typst() end, { plural = true }),
    entry("post-render-dashboard", function() return render_dashboard() end, { plural = true }),

    entry("post-ojs", function() return ojs() end),

    entry("post-render-pandoc3-figure", function() return render_pandoc3_figure() end,
      { flags = { "has_pandoc3_figure" } }),

    -- extensible rendering
    entry("post-render_extended_nodes", function() return render_extended_nodes() end),

    -- inject required packages post-rendering
    entry("layout-meta-inject-latex-packages",
      function() return layout_meta_inject_latex_packages() end),

    -- format fixups post rendering
    entry("post-render-latex-fixups", function() return render_latex_fixups() end,
      { plural = true }),
    entry("post-render-docx-fixups", function() return render_docx_fixups() end),
    entry("post-render-html-fixups", function() return render_html_fixups() end),
    entry("post-render-ipynb-fixups", function() return render_ipynb_fixups() end),
    entry("post-render-typst-fixups", function() return render_typst_fixups() end),
    entry("post-render-typst-css-to-props",
      function() return render_typst_css_property_processing() end),
    entry("post-render-typst-brand-yaml", function() return render_typst_brand_yaml() end),
    entry("post-render-gfm-fixups", function() return render_gfm_fixups() end),
    entry("post-render-hugo-fixups", function() return render_hugo_fixups() end),
    entry("post-render-email", function() return render_email() end, { plural = true }),
    entry("post-render-pptx-fixups", function() return render_pptx_fixups() end),
    entry("post-render-revealjs-fixups", function() return render_reveal_fixups() end),
  }
end

local function finalize_filters()
  return {
    -- quarto-finalize
    bundle("finalize-combined", {
      member("file_metadata", function() return file_metadata() end),
      member("mediabag_filter", function() return mediabag_filter() end),
      member("inject_vault_content_into_rawlatex",
        function() return inject_vault_content_into_rawlatex() end),
    }),
    entry("finalize-bookCleanup", function() return bookCleanup() end),
    entry("finalize-cites", function() return writeCites() end),
    entry("finalize-metaCleanup", function() return metaCleanup() end),
    entry("finalize-dependencies", function() return dependencies() end),
    entry("finalize-combined-1", function() return finalize_combined_1() end),
    entry("finalize-section-ids", function() return section_ids() end),
    -- finalize-coalesce-raw (coalesce_raw), finalize-descaffold (descaffold)
    entry("finalize-wrapped-writer", function() return wrapped_writer() end),
    -- finalize-typst-state (setup_typst_state)
  }
end

local function layout_filters()
  return {
    entry("manuscript filtering", function() return manuscript() end),
    -- Quarto 1 gives both entries the same name
    entry("manuscript filtering unroll", function() return manuscriptUnroll() end,
      { display_name = "manuscript filtering" }),
    entry("layout-lightbox", function() return lightbox() end,
      { plural = true, flags = { "has_lightbox" } }),
    entry("layout-columns-preprocess", function() return columns_preprocess() end),
    entry("layout-columns", function() return columns() end),
    entry("layout-cites-preprocess", function() return cites_preprocess() end),
    entry("layout-cites", function() return cites() end),
    entry("layout-panels", function() return layout_panels() end),
    entry("post-fold-code-and-lift-codeblocks-from-floats",
      function() return fold_code_and_lift_codeblocks() end),
  }
end

local function crossref_filters()
  return {
    entry("crossref-preprocess-floats", function() return crossref_mark_subfloats() end),
    entry("crossref-preprocessTheorems", function() return crossref_preprocess_theorems() end,
      { flags = { "has_theorem_refs" } }),
    bundle("crossref-combineFilters", {
      member("file_metadata", function() return file_metadata() end),
      member("qmd", function() return qmd() end),
      member("sections", function() return sections() end),
      member("crossref_figures", function() return crossref_figures() end),
      member("equations", function() return equations() end),
      member("crossref_theorems", function() return crossref_theorems() end),
      member("crossref_callouts", function() return crossref_callouts() end),
    }),
    entry("crossref-resolveRefs", function() return resolveRefs() end,
      { flags = { "has_cites" } }),
    entry("crossref-crossrefMetaInject", function() return crossrefMetaInject() end),
    entry("crossref-writeIndex", function() return writeIndex() end),
  }
end

return function()
  return {
    init = init_filters(),
    normalize = normalize_filters(),
    pre = pre_filters(),
    post = post_filters(),
    finalize = finalize_filters(),
    layout = layout_filters(),
    crossref = crossref_filters(),
  }
end
