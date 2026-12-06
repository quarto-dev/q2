export type EditorRuntimeKind =
  | 'hub-authenticated'
  | 'hub-unauthenticated'
  | 'preview-embed'
  | 'local-editor';

export interface EditorRuntime {
  kind: EditorRuntimeKind;
  collaboration: boolean;
  presence: boolean;
  persistence: 'indexeddb' | 'memory';
  serverApis: {
    auth: boolean;
    preview: boolean;
    health: boolean;
    execution: boolean;
    diagnostics: boolean;
  };
  repositoryPolicy: {
    storage: 'indexeddb' | 'memory';
    network: 'websocket' | 'none';
    server: string;
  };
  sandboxUrl: string | null;
}

export function resolveEditorRuntime(): EditorRuntime {
  const localEditor = import.meta.env.VITE_LOCAL_EDITOR === '1';
  const previewEmbed = import.meta.env.VITE_PREVIEW_EMBED === '1';
  if (localEditor && previewEmbed) {
    throw new Error('VITE_LOCAL_EDITOR and VITE_PREVIEW_EMBED are mutually exclusive');
  }

  const testAuthEnabled =
    import.meta.env.VITE_E2E === '1' &&
    typeof window !== 'undefined' &&
    (window as unknown as { __QUARTO_TEST_AUTH_ENABLED__?: boolean })
      .__QUARTO_TEST_AUTH_ENABLED__ === true;
  const authenticated = !localEditor && !previewEmbed &&
    Boolean(import.meta.env.VITE_GOOGLE_CLIENT_ID || testAuthEnabled);
  const kind: EditorRuntimeKind = localEditor
    ? 'local-editor'
    : previewEmbed
      ? 'preview-embed'
      : authenticated
        ? 'hub-authenticated'
        : 'hub-unauthenticated';
  const persistence = kind === 'preview-embed' ? 'memory' : 'indexeddb';
  const server = localEditor
    ? 'local://browser'
    : import.meta.env.VITE_DEFAULT_SYNC_SERVER ||
      (import.meta.env.VITE_HUB_BASE_PATH
        ? `${import.meta.env.VITE_HUB_BASE_PATH}/ws`
        : 'wss://sync.automerge.org');

  return {
    kind,
    collaboration: !localEditor,
    presence: !localEditor,
    persistence,
    serverApis: {
      auth: authenticated,
      preview: !localEditor,
      health: previewEmbed,
      execution: !localEditor,
      diagnostics: !localEditor,
    },
    repositoryPolicy: {
      storage: persistence,
      network: localEditor ? 'none' : 'websocket',
      server,
    },
    sandboxUrl: import.meta.env.VITE_Q2_SANDBOXED_PREVIEW_URL || null,
  };
}
