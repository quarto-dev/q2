import { z } from 'zod';

// Color scheme types
export const ColorSchemeSchema = z.enum(['auto', 'dark', 'light']);
export type ColorScheme = z.infer<typeof ColorSchemeSchema>;

// Schema definition - single source of truth
//
// The Attribution overlay is intentionally NOT persisted. It lives as
// session-only React state in Editor.tsx and is toggled via the pill
// in the replay bar — treating it as an inspection mode rather than a
// setting avoids leaking a previously-curious view across reloads.
export const UserPreferencesSchema = z.object({
  version: z.literal(1),
  scrollSyncEnabled: z.boolean(),
  errorOverlayCollapsed: z.boolean(),
  colorScheme: ColorSchemeSchema,
  /**
   * P3.2: nesting-cursor mode for nested blocks (default-ON).
   * When true, the preview iframe descends into nested list/quote blocks
   * and enables per-level editing. The flag gates the expensive
   * `regenerateNestedBuffers` WASM pass — off means that call is
   * unreachable.
   */
  unlockNestingCursor: z.boolean().default(true),
  /**
   * bd-j1nto6eq: rich-text (tiptap) block editor in the q2-preview pane
   * (default-ON). When true, clicking an editable paragraph or heading opens
   * the WYSIWYG editor instead of the monospaced textarea; unsupported block
   * types fall back to the textarea. Mirrors the q2 preview SPA default.
   * `.default(true)` keeps prefs written before this key existed parsing
   * cleanly (see the regression test in schema.test.ts).
   */
  richText: z.boolean().default(true),
  /**
   * Local document branches (fork / compare / merge-to-main) — shows the
   * BranchBar above the editor. Experimental, default-OFF. `.default(false)`
   * keeps prefs written before this key existed parsing cleanly.
   */
  documentBranches: z.boolean().default(false),
  /**
   * AST diff prototype — shows the AstDiffBar above the editor (snapshot the
   * document's AST, edit, then compare: the diff is rendered as editorial
   * marks). Experimental, default-OFF. `.default(false)` keeps prefs written
   * before this key existed parsing cleanly.
   */
  astDiff: z.boolean().default(false),
  /**
   * bd-ew0vak6b: q2-preview block editing on/off (default-ON) — the Edit
   * pill in the document bottom bar. When false the preview iframe runs
   * with no content editing (`editingDisabled`): no edit affordances, links
   * are plain links. Comments can still be added and resolved (GH #973),
   * unlike a read-only `q2 preview` without `--allow-edit`. Persisted
   * (unlike the session-only Authors/Comments toggles) because read mode
   * is a way of working that should survive reloads. `.default(true)`
   * keeps prefs written before this key existed parsing cleanly.
   */
  previewEditing: z.boolean().default(true),
});

// Infer TypeScript type from schema
export type UserPreferences = z.infer<typeof UserPreferencesSchema>;

// Keys that can be updated (excludes version)
export type PreferenceKey = keyof Omit<UserPreferences, 'version'>;

// Default values
export const DEFAULT_PREFERENCES: UserPreferences = {
  version: 1,
  scrollSyncEnabled: true,
  errorOverlayCollapsed: true, // collapsed by default
  colorScheme: 'auto',
  unlockNestingCursor: true,    // nesting-cursor ON by default (P3.2)
  richText: true,               // rich-text editor ON by default (bd-j1nto6eq)
  documentBranches: false,      // experimental branch bar OFF by default
  astDiff: false,               // experimental AST diff bar OFF by default
  previewEditing: true,         // q2-preview block editing ON by default (bd-ew0vak6b)
};

// Validation function - returns valid preferences or defaults
export function validatePreferences(data: unknown): UserPreferences {
  const result = UserPreferencesSchema.safeParse(data);
  return result.success ? result.data : DEFAULT_PREFERENCES;
}
