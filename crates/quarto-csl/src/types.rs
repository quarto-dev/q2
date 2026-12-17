//! Core CSL (Citation Style Language) types with source tracking.
//!
//! This module defines the semantic types for CSL 1.0.2, each with associated
//! source location information for error reporting.

use quarto_source_map::SourceInfo;
use std::collections::HashMap;

/// A parsed CSL style with source tracking.
#[derive(Debug, Clone)]
pub struct Style {
    /// CSL version (e.g., "1.0").
    pub version: String,
    /// Version attribute source location.
    pub version_source: SourceInfo,

    /// Style class: "in-text" or "note".
    pub class: StyleClass,

    /// Default locale for the style (e.g., "en-US").
    pub default_locale: Option<String>,

    /// Style options (e.g., demote-non-dropping-particle).
    pub options: StyleOptions,

    /// Style info (title, author, etc.).
    pub info: Option<StyleInfo>,

    /// Locale overrides defined in the style.
    pub locales: Vec<Locale>,

    /// Macro definitions, keyed by name.
    pub macros: HashMap<String, Macro>,

    /// Citation layout.
    pub citation: Layout,

    /// Bibliography layout (optional).
    pub bibliography: Option<Layout>,

    /// Style-level name formatting options.
    pub name_options: InheritableNameOptions,

    /// Style-level names-delimiter (delimiter between name variable groups).
    /// Inherited by layouts if they don't specify their own.
    pub names_delimiter: Option<String>,

    /// Source location of the entire style element.
    pub source_info: SourceInfo,
}

/// Style class: determines citation format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleClass {
    /// In-text citations (author-date, numeric).
    InText,
    /// Note-based citations (footnotes, endnotes).
    Note,
}

/// Style-level options.
#[derive(Debug, Clone, Default)]
pub struct StyleOptions {
    /// How to handle non-dropping particles in sorting.
    pub demote_non_dropping_particle: DemoteNonDroppingParticle,
    /// Initialize names with hyphens.
    pub initialize_with_hyphen: bool,
    /// Page range format.
    pub page_range_format: Option<PageRangeFormat>,
    /// Limit day ordinals to day 1 only.
    /// When true, only the 1st day gets an ordinal suffix (e.g., "1st"),
    /// other days are rendered as plain numbers (e.g., "2", "3").
    pub limit_day_ordinals_to_day_1: bool,
    /// Whether to move trailing punctuation inside closing quotes.
    /// When true, periods and commas immediately following a closing quote
    /// are moved inside the quote (American English style).
    /// Defaults to false (British English style).
    pub punctuation_in_quote: bool,
    /// Whether the style explicitly uses the year-suffix variable.
    /// When true, year suffix is not added implicitly to dates.
    pub uses_year_suffix_variable: bool,
    /// Source location.
    pub source_info: Option<SourceInfo>,
}

/// Demote non-dropping particle option.
///
/// Default is `DisplayAndSort` per CSL spec and Haskell citeproc.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DemoteNonDroppingParticle {
    /// Never demote.
    Never,
    /// Demote for sorting only.
    SortOnly,
    /// Demote for display and sorting.
    #[default]
    DisplayAndSort,
}

/// Page range format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageRangeFormat {
    /// Chicago Manual of Style 15th edition (and earlier "chicago" format).
    /// More aggressive abbreviation for 4-digit numbers with many changed digits.
    Chicago15,
    /// Chicago Manual of Style 16th edition.
    /// Simpler rules - always use minimal-two except for special cases.
    Chicago16,
    /// Expand abbreviated ranges to full form with prefixes on both numbers.
    Expanded,
    /// Keep only the changed digits (minimum 1).
    Minimal,
    /// Keep at least 2 digits in the second number.
    MinimalTwo,
}

/// Style metadata.
#[derive(Debug, Clone)]
pub struct StyleInfo {
    /// Style title.
    pub title: Option<String>,
    /// Short title.
    pub title_short: Option<String>,
    /// Style ID (URI).
    pub id: Option<String>,
    /// Authors.
    pub authors: Vec<Contributor>,
    /// Contributors.
    pub contributors: Vec<Contributor>,
    /// Categories.
    pub categories: Vec<Category>,
    /// Last updated timestamp.
    pub updated: Option<String>,
    /// Source location.
    pub source_info: SourceInfo,
}

/// A contributor (author or contributor).
#[derive(Debug, Clone)]
pub struct Contributor {
    pub name: Option<String>,
    pub email: Option<String>,
    pub uri: Option<String>,
}

/// Style category.
#[derive(Debug, Clone)]
pub struct Category {
    /// Citation format (author-date, numeric, note, etc.).
    pub citation_format: Option<String>,
    /// Field (science, humanities, etc.).
    pub field: Option<String>,
}

/// A locale definition with terms and date formats.
#[derive(Debug, Clone)]
pub struct Locale {
    /// Language code (e.g., "en", "en-US").
    pub lang: Option<String>,
    /// Terms defined in this locale.
    pub terms: Vec<Term>,
    /// Date formats.
    pub date_formats: Vec<DateFormat>,
    /// Style options that can be overridden in locale.
    pub options: Option<StyleOptions>,
    /// Source location.
    pub source_info: SourceInfo,
}

/// A term definition.
#[derive(Debug, Clone)]
pub struct Term {
    /// Term name (e.g., "and", "editor").
    pub name: String,
    /// Term form (long, short, verb, verb-short, symbol).
    pub form: TermForm,
    /// Single form of the term.
    pub single: Option<String>,
    /// Plural form of the term.
    pub multiple: Option<String>,
    /// Simple value (when single/multiple not used).
    pub value: Option<String>,
    /// Source location.
    pub source_info: SourceInfo,
}

/// Term form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TermForm {
    #[default]
    Long,
    Short,
    Verb,
    VerbShort,
    Symbol,
}

/// A date format definition.
#[derive(Debug, Clone)]
pub struct DateFormat {
    /// Date form (text, numeric).
    pub form: DateForm,
    /// Date parts.
    pub parts: Vec<DatePart>,
    /// Delimiter between date parts.
    pub delimiter: Option<String>,
    /// Source location.
    pub source_info: SourceInfo,
}

/// Date form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DateForm {
    #[default]
    Text,
    Numeric,
}

/// A macro definition.
#[derive(Debug, Clone)]
pub struct Macro {
    /// Macro name.
    pub name: String,
    /// Name attribute source location.
    pub name_source: SourceInfo,
    /// Elements in this macro.
    pub elements: Vec<Element>,
    /// Source location of the entire macro element.
    pub source_info: SourceInfo,
}

/// Citation collapse mode.
///
/// Controls how citations are grouped and collapsed within a single citation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Collapse {
    /// No collapsing.
    #[default]
    None,
    /// Collapse by citation number into ranges: "[1-3]" instead of "[1, 2, 3]".
    CitationNumber,
    /// Collapse by author, then show years: "(Smith 1900, 2000)" instead of "(Smith 1900, Smith 2000)".
    Year,
    /// Collapse by author and year, show suffixes: "(Smith 2000a, b)".
    YearSuffix,
    /// Like YearSuffix but with ranges: "(Smith 2000a-c)".
    YearSuffixRanged,
}

/// Disambiguation strategy for citations.
///
/// Controls how ambiguous citations (citations that render identically
/// but refer to different works) are disambiguated.
#[derive(Debug, Clone, Default)]
pub struct DisambiguationStrategy {
    /// Add names to et-al truncated lists until disambiguation.
    pub add_names: bool,
    /// Add given names (initials or full) according to the rule.
    pub add_givenname: Option<GivenNameDisambiguationRule>,
    /// Add year suffixes (a, b, c...) to disambiguate.
    pub add_year_suffix: bool,
}

/// Rule for disambiguating by given name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GivenNameDisambiguationRule {
    /// Expand all ambiguous names everywhere.
    AllNames,
    /// Like AllNames but use initials only.
    AllNamesWithInitials,
    /// Only expand the first author.
    PrimaryName,
    /// Like PrimaryName but use initials only.
    PrimaryNameWithInitials,
    /// Expand names per-citation (minimal expansion).
    ByCite,
}

/// Second-field-align option for bibliography layouts.
///
/// This option creates a two-column layout in the bibliography where the first
/// element (typically citation-number or label) is in a left margin column,
/// and the rest of the content is in a right-aligned inline column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecondFieldAlign {
    /// Flush: The second field starts immediately after the first.
    Flush,
    /// Margin: The second field is aligned to a margin position.
    Margin,
}

/// Rule for subsequent-author-substitute in bibliography.
///
/// Controls how repeated author names are replaced with a substitute string
/// (typically "———" or "---") in consecutive bibliography entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SubsequentAuthorSubstituteRule {
    /// Replace entire name list when ALL names match (default).
    #[default]
    CompleteAll,
    /// Replace each name individually when ALL names match.
    CompleteEach,
    /// Replace each matching name from the start.
    PartialEach,
    /// Replace only the first name if it matches.
    PartialFirst,
}

/// A layout (for citation or bibliography).
#[derive(Debug, Clone)]
pub struct Layout {
    /// Formatting for the layout.
    pub formatting: Formatting,
    /// Delimiter between citations/entries.
    pub delimiter: Option<String>,
    /// Sort keys (for bibliography).
    pub sort: Option<Sort>,
    /// Inheritable name options (from citation/bibliography element).
    pub name_options: InheritableNameOptions,
    /// Delimiter between name variable groups in a `<names>` element.
    /// When a `<names>` element contains multiple variables (e.g., "author editor"),
    /// this delimiter is used between the groups. Inherited from `names-delimiter`
    /// attribute on citation/bibliography/style elements.
    pub names_delimiter: Option<String>,
    /// Elements in the layout.
    pub elements: Vec<Element>,
    /// Citation collapse mode (only for citation layouts).
    pub collapse: Collapse,
    /// Delimiter between items in a collapsed group.
    /// Defaults to ", " if not specified.
    pub cite_group_delimiter: Option<String>,
    /// Delimiter after a collapsed group.
    pub after_collapse_delimiter: Option<String>,
    /// Delimiter between year suffixes when collapsing.
    pub year_suffix_delimiter: Option<String>,
    /// Disambiguation strategy (only for citation layouts).
    pub disambiguation: DisambiguationStrategy,
    /// Maximum distance (in notes) for near-note position detection.
    /// Defaults to 5 per CSL spec.
    pub near_note_distance: u32,
    /// Second-field-align option (bibliography only).
    /// When set, the first element of each entry is wrapped in a left-margin div,
    /// and the rest is wrapped in a right-inline div.
    pub second_field_align: Option<SecondFieldAlign>,
    /// `hanging-indent="true"` (bibliography only): entries are set with a
    /// hanging indent. Pandoc marks the bibliography div with the
    /// `hanging-indent` class for it.
    pub hanging_indent: bool,
    /// Subsequent author substitute string (bibliography only).
    /// When set, repeated author names in consecutive entries are replaced
    /// with this string (e.g., "———" or "---").
    pub subsequent_author_substitute: Option<String>,
    /// Rule for how to apply subsequent-author-substitute (bibliography only).
    /// Defaults to CompleteAll if subsequent_author_substitute is set.
    pub subsequent_author_substitute_rule: SubsequentAuthorSubstituteRule,
    /// Source location.
    pub source_info: SourceInfo,
}

/// Inheritable name formatting options.
///
/// These options can be set on style, citation, bibliography, or names elements
/// and inherit down to name elements. More specific levels override general levels.
#[derive(Debug, Clone, Default)]
pub struct InheritableNameOptions {
    /// And word/symbol.
    pub and: Option<NameAnd>,
    /// Delimiter between names.
    pub delimiter: Option<String>,
    /// Delimiter before last name.
    pub delimiter_precedes_last: Option<DelimiterPrecedesLast>,
    /// Delimiter before et-al.
    pub delimiter_precedes_et_al: Option<DelimiterPrecedesLast>,
    /// Et-al threshold.
    pub et_al_min: Option<u32>,
    /// Et-al use first.
    pub et_al_use_first: Option<u32>,
    /// Et-al use last (show last author after ellipsis).
    pub et_al_use_last: Option<bool>,
    /// Whether to initialize given names. Defaults to true.
    /// When false, given names are not broken into initials even if initialize-with is set.
    pub initialize: Option<bool>,
    /// Initialize with.
    pub initialize_with: Option<String>,
    /// Name form (long, short).
    pub form: Option<NameForm>,
    /// Name-as-sort-order (first, all).
    pub name_as_sort_order: Option<NameAsSortOrder>,
    /// Sort separator.
    pub sort_separator: Option<String>,
}

impl InheritableNameOptions {
    /// Merge two InheritableNameOptions, with `self` taking precedence over `other`.
    ///
    /// This implements the CSL inheritance model where more specific levels
    /// (name → names → layout → style) override general levels.
    pub fn merge(&self, other: &Self) -> Self {
        Self {
            and: self.and.or(other.and),
            delimiter: self.delimiter.clone().or_else(|| other.delimiter.clone()),
            delimiter_precedes_last: self
                .delimiter_precedes_last
                .or(other.delimiter_precedes_last),
            delimiter_precedes_et_al: self
                .delimiter_precedes_et_al
                .or(other.delimiter_precedes_et_al),
            et_al_min: self.et_al_min.or(other.et_al_min),
            et_al_use_first: self.et_al_use_first.or(other.et_al_use_first),
            et_al_use_last: self.et_al_use_last.or(other.et_al_use_last),
            initialize: self.initialize.or(other.initialize),
            initialize_with: self
                .initialize_with
                .clone()
                .or_else(|| other.initialize_with.clone()),
            form: self.form.or(other.form),
            name_as_sort_order: self.name_as_sort_order.or(other.name_as_sort_order),
            sort_separator: self
                .sort_separator
                .clone()
                .or_else(|| other.sort_separator.clone()),
        }
    }

    /// Convert a Name element's options to InheritableNameOptions.
    pub fn from_name(name: &Name) -> Self {
        Self {
            and: name.and,
            delimiter: name.delimiter.clone(),
            delimiter_precedes_last: name.delimiter_precedes_last,
            delimiter_precedes_et_al: name.delimiter_precedes_et_al,
            et_al_min: name.et_al_min,
            et_al_use_first: name.et_al_use_first,
            et_al_use_last: name.et_al_use_last,
            initialize: name.initialize,
            initialize_with: name.initialize_with.clone(),
            form: name.form,
            name_as_sort_order: name.name_as_sort_order,
            sort_separator: name.sort_separator.clone(),
        }
    }
}

/// Sort specification.
#[derive(Debug, Clone)]
pub struct Sort {
    /// Sort keys.
    pub keys: Vec<SortKey>,
    /// Source location.
    pub source_info: SourceInfo,
}

/// A sort key.
#[derive(Debug, Clone)]
pub struct SortKey {
    /// Variable or macro to sort by.
    pub key: SortKeyType,
    /// Sort order.
    pub sort_order: SortOrder,
    /// Override for et-al-min when evaluating this key.
    /// Maps from the CSL `names-min` attribute.
    pub names_min: Option<u32>,
    /// Override for et-al-use-first when evaluating this key.
    /// Maps from the CSL `names-use-first` attribute.
    pub names_use_first: Option<u32>,
    /// Override for et-al-use-last when evaluating this key.
    /// Maps from the CSL `names-use-last` attribute.
    pub names_use_last: Option<bool>,
    /// Source location.
    pub source_info: SourceInfo,
}

/// Sort key type.
#[derive(Debug, Clone)]
pub enum SortKeyType {
    Variable(String),
    Macro(String),
}

/// Sort order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortOrder {
    #[default]
    Ascending,
    Descending,
}

/// A CSL element (text, names, date, etc.).
#[derive(Debug, Clone)]
pub struct Element {
    /// The element type.
    pub element_type: ElementType,
    /// Formatting attributes.
    pub formatting: Formatting,
    /// Source location.
    pub source_info: SourceInfo,
}

/// Element type variants.
#[derive(Debug, Clone)]
pub enum ElementType {
    /// Text element.
    Text(TextElement),
    /// Number element.
    Number(NumberElement),
    /// Label element.
    Label(LabelElement),
    /// Names element.
    Names(NamesElement),
    /// Date element.
    Date(DateElement),
    /// Group element.
    Group(GroupElement),
    /// Choose element (conditionals).
    Choose(ChooseElement),
}

/// Text element.
#[derive(Debug, Clone)]
pub struct TextElement {
    /// Text source.
    pub source: TextSource,
}

/// Variable form (for text variables).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VariableForm {
    /// Long form (default) - use the variable as-is.
    #[default]
    Long,
    /// Short form - use the `-short` variant (e.g., `title-short` for `title`).
    Short,
}

/// Text source variants.
#[derive(Debug, Clone)]
pub enum TextSource {
    /// Variable reference.
    Variable {
        name: String,
        name_source: SourceInfo,
        /// Variable form (long or short).
        form: VariableForm,
    },
    /// Macro reference.
    Macro {
        name: String,
        name_source: SourceInfo,
    },
    /// Term reference.
    Term {
        name: String,
        form: TermForm,
        plural: bool,
    },
    /// Literal value.
    Value { value: String },
}

/// Number element.
#[derive(Debug, Clone)]
pub struct NumberElement {
    /// Variable name.
    pub variable: String,
    /// Number form.
    pub form: NumberForm,
}

/// Number form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NumberForm {
    #[default]
    Numeric,
    Ordinal,
    LongOrdinal,
    Roman,
}

/// Label element.
#[derive(Debug, Clone)]
pub struct LabelElement {
    /// Variable name.
    pub variable: String,
    /// Label form.
    pub form: TermForm,
    /// Plural handling.
    pub plural: LabelPlural,
}

/// Label plural handling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LabelPlural {
    #[default]
    Contextual,
    Always,
    Never,
}

/// Names element.
#[derive(Debug, Clone)]
pub struct NamesElement {
    /// Variable names (e.g., "author", "editor").
    pub variables: Vec<String>,
    /// Delimiter between name variable groups.
    /// When multiple variables are specified, this delimiter separates the groups.
    pub delimiter: Option<String>,
    /// Name formatting.
    pub name: Option<Name>,
    /// Et-al formatting.
    pub et_al: Option<EtAl>,
    /// Label for the names.
    pub label: Option<NamesLabel>,
    /// Whether the label appears before the name in the CSL.
    /// If true, output is "Ed. by John Doe", otherwise "John Doe (ed.)".
    pub label_before_name: bool,
    /// Substitute elements if names are empty.
    pub substitute: Option<Vec<Element>>,
}

/// Name formatting.
#[derive(Debug, Clone, Default)]
pub struct Name {
    /// And word/symbol.
    pub and: Option<NameAnd>,
    /// Delimiter between names.
    pub delimiter: Option<String>,
    /// Delimiter before last name.
    pub delimiter_precedes_last: Option<DelimiterPrecedesLast>,
    /// Delimiter before et-al.
    pub delimiter_precedes_et_al: Option<DelimiterPrecedesLast>,
    /// Et-al threshold.
    pub et_al_min: Option<u32>,
    /// Et-al use first.
    pub et_al_use_first: Option<u32>,
    /// Et-al use last (show last author after ellipsis).
    pub et_al_use_last: Option<bool>,
    /// Whether to initialize given names. Defaults to true.
    /// When false, given names are not broken into initials even if initialize-with is set.
    pub initialize: Option<bool>,
    /// Initialize with.
    pub initialize_with: Option<String>,
    /// Name form (long, short). None means inherit from parent level.
    pub form: Option<NameForm>,
    /// Name-as-sort-order (first, all).
    pub name_as_sort_order: Option<NameAsSortOrder>,
    /// Sort separator.
    pub sort_separator: Option<String>,
    /// Formatting for family name part (from `<name-part name="family">`).
    pub family_formatting: Option<Formatting>,
    /// Formatting for given name part (from `<name-part name="given">`).
    pub given_formatting: Option<Formatting>,
    /// Formatting for the entire name output (prefix, suffix, etc. from `<name>` element).
    /// Used to wrap the complete formatted names output.
    pub formatting: Option<Formatting>,
    /// Source location.
    pub source_info: Option<SourceInfo>,
}

/// Name-as-sort-order option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameAsSortOrder {
    /// Only the first name is inverted (Family, Given).
    First,
    /// All names are inverted.
    All,
}

/// Name "and" option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameAnd {
    Text,
    Symbol,
}

/// Delimiter precedes last option.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DelimiterPrecedesLast {
    #[default]
    Contextual,
    Always,
    Never,
    AfterInvertedName,
}

/// Name form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum NameForm {
    #[default]
    Long,
    Short,
    Count,
}

/// Et-al element.
#[derive(Debug, Clone, Default)]
pub struct EtAl {
    /// Term to use (default "et-al").
    pub term: Option<String>,
    /// Formatting to apply to the et-al term.
    pub formatting: Option<Formatting>,
}

/// Label in names element.
#[derive(Debug, Clone)]
pub struct NamesLabel {
    /// Label form.
    pub form: TermForm,
    /// Plural handling.
    pub plural: LabelPlural,
    /// Formatting.
    pub formatting: Formatting,
    /// Source location.
    pub source_info: SourceInfo,
}

/// Date element.
#[derive(Debug, Clone)]
pub struct DateElement {
    /// Variable name.
    pub variable: String,
    /// Date form (if using localized format).
    pub form: Option<DateForm>,
    /// Which date parts to render (year, year-month, year-month-day).
    pub date_parts: DatePartsFilter,
    /// Date parts (inline definitions, used to override locale formats).
    pub parts: Vec<DatePart>,
    /// Delimiter between date parts.
    pub delimiter: Option<String>,
    /// Date range delimiter.
    pub range_delimiter: Option<String>,
}

/// Which parts of a date to render.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DatePartsFilter {
    /// Render only year.
    Year,
    /// Render year and month.
    YearMonth,
    /// Render year, month, and day.
    #[default]
    YearMonthDay,
}

/// Date part.
#[derive(Debug, Clone)]
pub struct DatePart {
    /// Part name (year, month, day).
    pub name: DatePartName,
    /// Part form.
    pub form: Option<DatePartForm>,
    /// Formatting.
    pub formatting: Formatting,
    /// Range delimiter.
    pub range_delimiter: Option<String>,
    /// Strip periods from abbreviated months.
    pub strip_periods: bool,
    /// Source location.
    pub source_info: SourceInfo,
}

/// Date part name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatePartName {
    Year,
    Month,
    Day,
}

/// Date part form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatePartForm {
    Long,
    Short,
    Numeric,
    NumericLeadingZeros,
    Ordinal,
}

/// Group element.
#[derive(Debug, Clone)]
pub struct GroupElement {
    /// Child elements.
    pub elements: Vec<Element>,
    /// Delimiter between elements.
    pub delimiter: Option<String>,
}

/// Choose element (conditionals).
#[derive(Debug, Clone)]
pub struct ChooseElement {
    /// Branches (if, else-if, else).
    pub branches: Vec<ChooseBranch>,
}

/// A branch in a choose element.
#[derive(Debug, Clone)]
pub struct ChooseBranch {
    /// Conditions (empty for else branch).
    pub conditions: Vec<Condition>,
    /// Match type.
    pub match_type: MatchType,
    /// Elements in this branch.
    pub elements: Vec<Element>,
    /// Source location.
    pub source_info: SourceInfo,
}

/// Match type for conditions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MatchType {
    #[default]
    All,
    Any,
    None,
}

/// A condition.
#[derive(Debug, Clone)]
pub struct Condition {
    /// Condition type.
    pub condition_type: ConditionType,
    /// Source location.
    pub source_info: SourceInfo,
}

/// Condition type.
#[derive(Debug, Clone)]
pub enum ConditionType {
    /// Type matches (e.g., "book", "article").
    Type(Vec<String>),
    /// Variable exists and is non-empty.
    Variable(Vec<String>),
    /// Variable is numeric.
    IsNumeric(Vec<String>),
    /// Variable is uncertain date.
    IsUncertainDate(Vec<String>),
    /// Locator type matches.
    Locator(Vec<String>),
    /// Position matches.
    Position(Vec<Position>),
    /// Disambiguate flag.
    Disambiguate(bool),
}

/// Citation position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    First,
    Subsequent,
    IbidWithLocator,
    Ibid,
    NearNote,
}

/// Formatting attributes.
#[derive(Debug, Clone, Default)]
pub struct Formatting {
    /// Font style.
    pub font_style: Option<FontStyle>,
    /// Font variant.
    pub font_variant: Option<FontVariant>,
    /// Font weight.
    pub font_weight: Option<FontWeight>,
    /// Text decoration.
    pub text_decoration: Option<TextDecoration>,
    /// Vertical align.
    pub vertical_align: Option<VerticalAlign>,
    /// Text case.
    pub text_case: Option<TextCase>,
    /// Prefix.
    pub prefix: Option<String>,
    /// Suffix.
    pub suffix: Option<String>,
    /// Display mode.
    pub display: Option<Display>,
    /// Quotes.
    pub quotes: bool,
    /// Strip periods.
    pub strip_periods: bool,
    /// Delimiter between children (applied at render time, not during evaluation).
    /// This is key for proper punctuation handling - delimiters are stored as
    /// metadata and applied when rendering, allowing smart punctuation collision
    /// handling.
    pub delimiter: Option<String>,
    /// When true, affixes go inside formatting (for layout elements).
    /// When false, affixes go outside formatting (for regular text elements).
    /// This matches Pandoc citeproc's `formatAffixesInside` flag.
    pub affixes_inside: bool,
}

impl Formatting {
    /// Check if this formatting has any non-default values.
    pub fn has_any_formatting(&self) -> bool {
        self.font_style.is_some()
            || self.font_variant.is_some()
            || self.font_weight.is_some()
            || self.text_decoration.is_some()
            || self.vertical_align.is_some()
            || self.text_case.is_some()
            || self.prefix.is_some()
            || self.suffix.is_some()
            || self.display.is_some()
            || self.quotes
            || self.strip_periods
            || self.delimiter.is_some()
    }
}

/// Font style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontStyle {
    Normal,
    Italic,
    Oblique,
}

/// Font variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontVariant {
    Normal,
    SmallCaps,
}

/// Font weight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontWeight {
    Normal,
    Bold,
    Light,
}

/// Text decoration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextDecoration {
    None,
    Underline,
}

/// Vertical alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerticalAlign {
    Baseline,
    Sup,
    Sub,
}

/// Text case transformation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextCase {
    Lowercase,
    Uppercase,
    CapitalizeFirst,
    CapitalizeAll,
    Sentence,
    Title,
}

/// Display mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Display {
    Block,
    LeftMargin,
    RightInline,
    Indent,
}
