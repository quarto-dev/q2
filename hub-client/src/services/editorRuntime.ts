export type EditorRuntimeKind =
  | 'hub-authenticated'
  | 'hub-unauthenticated'
  | 'preview-embed'
  | 'local-editor';

export interface EditorRuntime {
  kind: EditorRuntimeKind;
}

export function resolveEditorRuntime(): EditorRuntime {
  const localEditor = import.meta.env.VITE_LOCAL_EDITOR === '1';
  const previewEmbed = import.meta.env.VITE_PREVIEW_EMBED === '1';
  if (localEditor && previewEmbed) {
    throw new Error('VITE_LOCAL_EDITOR and VITE_PREVIEW_EMBED are mutually exclusive');
  }
  if (localEditor) return { kind: 'local-editor' };
  if (previewEmbed) return { kind: 'preview-embed' };

  const testAuthEnabled =
    import.meta.env.VITE_E2E === '1' &&
    typeof window !== 'undefined' &&
    (window as unknown as { __QUARTO_TEST_AUTH_ENABLED__?: boolean })
      .__QUARTO_TEST_AUTH_ENABLED__ === true;
  return {
    kind:
      import.meta.env.VITE_GOOGLE_CLIENT_ID || testAuthEnabled
        ? 'hub-authenticated'
        : 'hub-unauthenticated',
  };
}
