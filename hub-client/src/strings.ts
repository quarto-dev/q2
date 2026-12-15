/**
 * User-facing strings — the single source of truth for hub-client copy.
 *
 * Not full i18n, but one module that enforces terminology by structure:
 * each concept is named exactly once, and components reference it instead
 * of re-typing (and re-inventing) the words. When you add user-facing
 * copy, add it here in the same commit.
 *
 * Copy conventions (from the Phase 2 copy audit):
 * - The ellipsis is the single Unicode character …, never three dots.
 * - Buttons, labels, and menu items use sentence case ("Copy link",
 *   not "Copy Link").
 * - A menu item that opens a dialog ends with …; an immediate action
 *   ("Delete", "Copy link") does not.
 * - One verb per concept: projects are "switched" (header), files are
 *   "opened", assets are "added", items are "renamed". "Remove" is
 *   reserved for sync-aware removal (a project leaves this device but
 *   isn't deleted for others); "Delete" destroys a file.
 *
 * Scope: the app chrome (header, sidebar, outline, dialogs,
 * notifications, tabs) is migrated. ProjectsHome and the classic
 * ProjectSelector keep local strings for now —
 * they share the common vocabulary below where trivially substitutable.
 *
 * Phase 2 deliverable of the UI/UX modernization plan.
 */

/** Shared vocabulary — actions and states used across components. */
/** The format key as the author wrote it: the TeX PDF artifact key `latex-pdf` stands for `format: pdf`. */
const declaredFormat = (key: string): string => (key === 'latex-pdf' ? 'pdf' : key);
/** The TeX family: a document the browser-only host cannot build, because it needs a TeX engine (`pdf`, its artifact key, and the `latex` source). */
const isTexFamily = (key: string): boolean => ['pdf', 'latex-pdf', 'latex'].includes(key);

export const projectParts = {
  loading: (part: string) => `Loading ${part}`,
  empty: (part: string) => `No ${part} to show`,
  unavailable: (part: string) => `${part} unavailable`,
} as const;

export const common = {
  cancel: 'Cancel',
  create: 'Create',
  rename: 'Rename',
  delete: 'Delete',
  close: 'Close',
  dismiss: 'Dismiss',
  save: 'Save',
  back: 'Back',
  loading: 'Loading…',
  /** Recovery action on an error surface that can be re-attempted. */
  retry: 'Try again',
  /** Recovery action when the only retry is a full page reload. */
  reload: 'Reload',
} as const;

/** Top bars (ProjectTopBar + DocumentTopBar, the editor shell top row). */
export const header = {
  switchProject: 'Switch project',
  shareProject: 'Share this project',
  fullscreenPreview: 'Fullscreen preview',
  printableTooltip:
    "Open a printable version in a new tab (use the browser's Print to save as PDF)",
  printableLabel: 'Open printable version in a new tab',
  toggleSidebar: 'Toggle sidebar',
  sidebarDrawerLabel: 'Sidebar',
  noFileSelected: 'No file selected',
} as const;

/** "Download as" (pandoc.wasm in the browser, or the native render in the preview embed). */
export const pdfPreview = {
  title: 'PDF preview',
  updating: 'Updating the PDF…',
  failedTitle: 'The PDF could not be updated.',
  failedKeeping: 'Showing the last PDF that compiled.',
  retry: 'Try again',
  warningsTitle: (n: number) => `${n} warning${n === 1 ? '' : 's'}`,
  dismissWarnings: 'Dismiss warnings',
  dismiss: 'Dismiss',
};

export const texSource = {
  title: 'LaTeX source',
  copy: 'Copy the LaTeX source',
  copied: 'Copied',
  updating: 'Updating the source…',
  failedTitle: 'The LaTeX source could not be updated.',
  failedKeeping: 'Showing the last source that built.',
  retry: 'Try again',
  empty: 'Building the LaTeX source…',
};

export const download = {
  buttonLabel: 'Download as',
  buttonTooltip: 'Download this document as another format',
  menuLabel: 'Download as',
  compilingPdf: 'Compiling the PDF…',
  startingCompiler: 'Starting the PDF compiler…',
  cancel: 'Cancel',
  dismiss: 'Dismiss',
  copyStatus: 'Copy this message',
  copiedStatus: 'Copied',
  statusRegionLabel: 'Download status',
  preparing: 'Preparing the document…',
  startingConverter: 'Starting the converter…',
  loadingFromCache: 'Loading the converter…',
  verifying: 'Verifying the converter…',
  compiling: 'Compiling the converter…',
  downloadingConverter: (loaded: string, total: string | null) =>
    total ? `Downloading the converter… ${loaded} of ${total}` : `Downloading the converter… ${loaded}`,
  downloadingConverterShort: 'Downloading the converter…',
  mounting: 'Preparing files…',
  converting: (label: string) => `Converting to ${label}…`,
  renderingNatively: (label: string) => `Rendering ${label}…`,
  /** A whole-book render, before each chapter (`index` is 1-based). */
  renderingChapter: (index: number, total: number, file: string) => `Rendering chapter ${index} of ${total}: ${file}`,
  bookDone: (chapters: number) => (chapters === 1 ? 'Book downloaded (1 chapter)' : `Book downloaded (${chapters} chapters)`),
  /** Menu entries for a document that is a chapter of a book project (docx, typst, pdf and epub). */
  downloadBookAs: (label: string) => `Download book as ${label}`,
  thisChapterOnly: 'This chapter only',
  captureFetchFailed: (n: number) =>
    n === 1
      ? 'The executed output of 1 chapter could not be fetched, so that chapter has its code cells as source.'
      : `The executed output of ${n} chapters could not be fetched, so those chapters have their code cells as source.`,
  serverBusy: 'The preview server is busy with another render. Try again in a moment.',
  cancelled: 'Download cancelled.',
  done: (fileName: string) => `Downloaded ${fileName}.`,
  warnings: (n: number) => (n === 1 ? '1 warning' : `${n} warnings`),
  unexecutedCells: (n: number) =>
    n === 1
      ? '1 code cell was not executed; its output is not in the file.'
      : `${n} code cells were not executed; their output is not in the file.`,
  typstDangling:
    'The .typ file names images and brand assets but does not include them, so it may have dangling resource references.',
  failed: {
    'request-failed': 'The document could not be prepared for download, so nothing was downloaded.',
    'native-failed': 'The document has errors, so nothing was downloaded. Fix them and try again.',
    'native-error': 'The preview server could not render the document.',
    'pandoc-error': 'The converter reported an error, so nothing was downloaded.',
    'typst-error': 'The PDF compiler reported an error, so nothing was downloaded.',
    'package-error': 'A Typst package the document needs could not be fetched, so nothing was downloaded. Check your connection and try again.',
    'invalid-request': 'The converter rejected the request, so nothing was downloaded.',
    unsupported:
      'This browser cannot run the converter. It needs WebAssembly exception handling (Chrome or Edge 137, Firefox 131, Safari 18.4).',
    blocked: 'The browser or an extension blocked the converter (workers or WebAssembly compilation).',
    'download-failed': 'The converter could not be downloaded. Check your connection and try again.',
    offline: 'You are offline and the converter is not saved yet. Connect once to download it (about 16 MB).',
    timeout: 'The conversion took too long and was stopped. A filter may be stuck in a loop.',
    'out-of-memory': 'The document needs more memory than this browser can give. Try fewer or smaller images.',
    crashed: 'The converter stopped unexpectedly. Try again.',
    done: '',
    cancelled: '',
  },
  /** Class "download": no preview, only a download for the document's own format. */
  noPreviewTitle: (label: string) => `No live preview for ${label} documents`,
  noPreviewBody: 'Download the rendered file to see it. It is rendered when you click, not while you edit.',
  downloadOwn: (label: string) => `Download ${label}`,
  /**
   * Class "neither": the control is disabled and says why. A declared `format: pdf` now resolves
   * to the artifact key `latex-pdf` (TeX output epic plan 2.2); the texts still say `pdf`, the
   * name the author wrote. The TeX family (`pdf`, `latex-pdf`, `latex`) gets the LaTeX wording: the
   * browser-only host has no TeX engine, while the `q2 preview` embed and viewer produce it natively.
   */
  neitherTitle: (format: string) => `No preview or download for ${declaredFormat(format)} documents`,
  neitherBody: (format: string) =>
    isTexFamily(format)
      ? `format: ${declaredFormat(format)} means LaTeX, which the browser can't run. To make a PDF here, use format: typst.`
      : `The browser can preview HTML and slides, and download Word, PowerPoint and EPUB. A document whose format is ${declaredFormat(format)} can't be shown or downloaded here.`,
  neitherDescription: (format: string) =>
    isTexFamily(format)
      ? `Download is unavailable: format: ${declaredFormat(format)} means LaTeX. Use format: typst to make a PDF in the browser.`
      : `Download is unavailable: documents with format ${declaredFormat(format)} can't be converted in the browser.`,
} as const;

/** SyncStatusBadge (FILES section + document bottom bar). */
export const syncStatus = {
  /** Prefix when disconnected (browser offline / socket down / no peer). */
  savingLocally: 'Offline',
  syncedAgo: (ago: string) => `synced ${ago}`,
  neverSynced: 'not synced',
  synced: 'Synced',
  justNow: 'just now',
  underMinuteAgo: '<1 minute ago',
  tooltip: 'Sync status — click for connection details',
} as const;

/** FileSidebar — file tree, search, and the row actions menu. */
export const fileSidebar = {
  treeLabel: 'Files',
  newFile: 'New file',
  addAsset: 'Add asset',
  searchPlaceholder: 'Search files…',
  searchLabel: 'Search files',
  resultsLabel: 'Search results',
  noMatches: 'No matches',
  emptyTitle: 'No files yet',
  emptyHint: 'Drop files here or click + to create',
  dropOverlay: 'Drop files to upload',
  actionsFor: (name: string) => `Actions for ${name}`,
  rowTooltip: (path: string, canOpenInNewTab: boolean) =>
    canOpenInNewTab ? `${path} — Ctrl/Cmd+click to open in new tab` : path,
  confirmDelete: (path: string) => `Delete ${path}?`,
  menuOpenInNewTab: 'Open in new tab',
  menuCopyLink: 'Copy share link',
  menuRename: common.rename,
  menuDelete: common.delete,
  newFolder: 'New folder',
  menuNewFileInside: 'New file inside',
  menuNewFolderInside: 'New folder inside',
  menuNewAssetInside: 'New asset inside',
  menuDownloadFolder: 'Download as zip',
  menuMove: 'Move…',
  menuDownload: 'Download',
  menuDeleteFolder: 'Delete folder',
  deleteFolderNotEmpty: 'Only empty folders can be deleted',
  folderEmpty: 'Empty',
  folderActionsFor: (name: string) => `Actions for folder ${name}`,
  rootActions: 'Actions for the project root',
  confirmDeleteFolder: (path: string) => `Delete folder ${path}?`,
} as const;

/** FolderPicker (New-file dialog's folder dropdown). */
export const folderPicker = {
  label: 'Choose folder',
  root: '(project root)',
} as const;

/** OutlinePanel. */
export const outline = {
  expand: (name: string) => `Expand ${name}`,
  collapse: (name: string) => `Collapse ${name}`,
  goTo: (name: string) => `Go to ${name}`,
  thumbnailAlt: (name: string) => `Thumbnail for ${name}`,
  loading: 'Loading outline',
  empty: 'No outline available',
} as const;

/** Sidebar section titles (rendered uppercase by the section header). */
export const sections = {
  files: 'FILES',
  outline: 'OUTLINE',
  project: 'PROJECT',
  status: 'STATUS',
  settings: 'SETTINGS',
  about: 'ABOUT',
} as const;

/** Outbound links to Quarto's own sites. */
export const links = {
  /** The Quarto Hub project site — every "Learn more" leads here. */
  quartoHub: 'https://quarto-dev.github.io/quarto-hub/',
} as const;

/**
 * The landing page at quarto-hub.com — what anyone without a session
 * sees, including someone arriving from an invite link (bd-g0uyp2v1).
 *
 * Wording is borrowed from the project site (links.quartoHub) so the two
 * describe the product the same way. One claim there is deliberately not
 * repeated: that a project link needs no account or Quarto install. That
 * is the product's intent, but this deployment is allowlisted and the
 * reader is looking at a sign-in button, so it would contradict the page
 * it sits on.
 */
export const landing = {
  product: 'Quarto Hub',
  /** Rendered as two lines: the second sentence is the turn. */
  taglineLead: 'Prose and code belong in one place.',
  taglineFollow: 'So do the people.',
  /**
   * Three sentences, each ending on its own new idea (Gopen's stress
   * position): live render, one .qmd, real-time collaboration. The
   * third deliberately does *not* end "…on the same project in Quarto
   * Hub" — the product name is the paragraph's own opening subject and
   * the reader is already on the site, so putting it last spends the
   * emphatic slot on the oldest information in the paragraph.
   */
  what:
    'Quarto Hub is a Quarto editor in the browser that renders while you type. ' +
    'Edit the markdown or the rendered page, and either way it is the same .qmd. ' +
    'Share a link and your team can collaborate on the same project in real time.',
  inviteOnly: 'quarto-hub.com is experimental and currently available by invite only.',
  learnMore: 'Learn more about Quarto Hub',
} as const;

/**
 * The demo disclaimer (bd-m6u9qu3u): what not to enter, and that nothing
 * entered is protected or returned. Rendered by components/DemoDisclaimer
 * on every card reachable without a session — the landing / sign-in
 * screen and the invite landing cards — above their sign-in button.
 *
 * Structured rather than written as markdown: those cards render before
 * the WASM markdown renderer (the About tab's) exists, and the formatting
 * is fixed anyway — a heading, then two paragraphs that each open with a
 * bold single-sentence lead. DemoDisclaimer builds the markup from this
 * shape, so each `lead` must stay one sentence and end with its own
 * period; the component joins `lead` and `body` with a space. The same
 * two paragraphs open resources/more-info.md (the About tab's "More
 * information"); keep the wording in step when editing either.
 */
export const demoDisclaimer = {
  heading: 'Disclaimer',
  useTestData: {
    lead: 'Use test data, not real data.',
    body:
      'This is a live demo of a product still in development. ' +
      'Please don’t enter anything sensitive, confidential, or proprietary — ' +
      'no customer data, credentials, internal business info, or anyone else’s ' +
      'personal information. If you wouldn’t post it on a public forum, ' +
      'don’t put it here.',
  },
  notProtected: {
    lead: 'Anything you enter is not protected, and we won’t return it.',
    body:
      'Data you share during this demo may be logged, cached, or otherwise ' +
      'retained by Posit and any third-party services the demo relies on. ' +
      'We don’t guarantee confidentiality, security, or deletion, and we can’t ' +
      'retrieve or return data you enter once the demo session ends. ' +
      'Enter information only if you’re comfortable with that.',
  },
} as const;

/** The three notification tiers (see components/notifications.css). */
export const notifications = {
  autoSaved: 'Auto-saved',
  updateAvailable: 'A new version is available.',
  ephemeralBanner: "Ephemeral session — edits won't be saved to disk",
  ephemeralTooltip:
    "Started without --allow-edit: edits sync live to everyone connected but are never written to the project's files. Restart the preview with --allow-edit to persist them.",
} as const;

/** Editor-shell dialogs. */
/** Document import (Import button, placement dialog, report; document import epic, P5). */
export const importDoc = {
  buttonLabel: 'Import document',
  buttonTooltip: 'Import a Word, OpenDocument, RTF, EPUB or PowerPoint file as a Quarto document',
  dialogTitle: (name: string) => `Import ${name}`,
  folderLabel: 'Folder:',
  nameLabel: 'Name:',
  /** Where the document's images will go: `dir` has no trailing slash. */
  mediaLine: (dir: string) => `Images will be stored in ${dir}/`,
  errorExists: 'A file with this name already exists in that folder',
  errorMediaExists: (dir: string) => `A folder named ${dir} already exists there`,
  errorExtension: 'The name must end in .qmd',
  errorEmptyName: 'Enter a name for the document',
  import: 'Import',
  cancel: 'Cancel',
  close: 'Close',
  progressRegionLabel: 'Import progress',
  progress: {
    reading: 'Reading the file…',
    'loading-pandoc': 'Starting the converter…',
    converting: 'Converting the document…',
    images: 'Processing images…',
    finishing: 'Finishing…',
  },
  writing: 'Adding the document to the project…',
  reportSucceeded: 'The document was imported.',
  reportSucceededWithNotes: 'The document was imported. Notes from the import:',
  reportFailed: 'The document could not be imported, so nothing was added to the project.',
  rescueWarning:
    'The document was converted, but browser storage failed. It is not saved and will be lost if you leave or reload this tab. Download the project ZIP or a document copy before continuing.',
  rescueHeadline: 'The converted files are available only in this tab.',
  rescueProjectZip: 'Download project ZIP',
  rescueQmd: 'Download QMD',
  rescueOriginal: 'Download original document',
  rescueZipFailed: (cause: string) => `The project ZIP could not be prepared: ${cause} Download the QMD and original document instead.`,
  groupErrors: (n: number) => (n === 1 ? '1 error' : `${n} errors`),
  groupWarnings: (n: number) => (n === 1 ? '1 warning' : `${n} warnings`),
  groupInfo: (n: number) => (n === 1 ? '1 note' : `${n} notes`),
  /** `import-write-failed`: `step` is e.g. "image 2 of 5" or "the document". */
  writeFailed: (step: string, path: string, cause: string) => `Could not add ${step} (${path}): ${cause}`,
  writeFailedAppeared: (path: string) => `A file appeared at ${path} while importing, so nothing was overwritten.`,
  writeFailedRenamed: (path: string, actual: string) =>
    `A different file appeared at ${path} while importing (the image would have been stored as ${actual}).`,
  /** `import-cleanup-failed`. */
  cleanupDeleteFailed: (path: string, cause: string) => `Could not remove ${path} after the failed import: ${cause}`,
  cleanupReplaced: (path: string) => `${path} was left in place because another change replaced it after the import wrote it.`,
  stepImage: (index: number, total: number) => `image ${index} of ${total}`,
  stepDocument: 'the document',
} as const;

export const dialogs = {
  newFile: {
    title: 'New file',
    templateLabel: 'Template:',
    blank: 'Blank file',
    folderLabel: 'Folder:',
    typeLabel: 'File type:',
    typeOther: 'Other',
    filenameLabel: 'Filename:',
    filenamePlaceholder: 'e.g., chapter1',
    filenamePlaceholderOther: 'e.g., styles.css',
    errorRequired: 'Filename is required',
    errorInvalidChars: 'Filename contains invalid characters',
    errorExists: 'A file with this name already exists',
  },
  searchFiles: {
    title: 'Search files',
  },
  moveFile: {
    title: (name: string) => `Move ${name}`,
    addTitle: (name: string) => `Add ${name}`,
    folderLabel: 'Folder:',
    nameLabel: 'Name:',
    move: 'Move',
    add: 'Add',
    errorFolderConflict: (folder: string) =>
      `Can't move folder: files already exist at ${folder}/…`,
    errorExists: 'A file with this name already exists in that folder',
  },
  newFolder: {
    title: 'New folder',
    parentLabel: 'Folder:',
    nameLabel: 'Name:',
    namePlaceholder: 'e.g., chapters',
    errorRequired: 'Folder name is required',
    errorInvalidChars: 'Folder name contains invalid characters',
    errorExists: 'A folder with this name already exists',
    errorFileExists: 'A file with this name already exists',
  },
  connectionStatus: {
    title: 'Connection status',
    account: 'Account',
    browserNetwork: 'Browser network',
    browserOnline: 'Online',
    browserOffline: 'Offline',
    webSocket: 'WebSocket',
    noSocket: 'No socket',
    peerHandshake: 'Peer handshake',
    peerEstablished: 'Established',
    peerNone: 'Not established',
    connectionLog: 'Connection log',
    lastEphemeralMessage: 'Last ephemeral message received',
    lastRemoteChange: 'Last remote change',
    lastReadReceipt: 'Last read receipt',
    thisFile: 'This file',
    project: 'Project',
    morePatches: (n: number) => `… and ${n} more`,
    never: 'Never',
  },
  share: {
    title: 'Share project',
    warning: 'Anyone with this link can access and edit this project permanently.',
    warningDetail: 'Only share with people you trust. This link cannot be revoked.',
    linkLabel: 'Shareable link:',
    copyLink: 'Copy link',
    copied: 'Copied!',
  },
  // Text overrides for the project-set variant of the share dialog (the
  // "link another browser" flow): the link carries the project set document,
  // which holds every project's document ID, so the warning is broader.
  linkBrowser: {
    title: 'Link another browser',
    warning: 'Anyone with this link can access and edit every project in your project list permanently.',
    warningDetail: 'Meant for linking your own browsers and devices — only share it with people you trust. The link cannot be revoked.',
  },
  newAsset: {
    title: 'Add asset to project',
    destinationLabel: 'Folder:',
    dropZone: 'Drag & drop files here',
    dropZoneOr: 'or',
    browse: 'Browse files',
    maxSize: (mb: number) => `Max file size: ${mb}MB`,
    sidebarHint: 'Drag & drop files directly into the sidebar or .qmd text to upload.',
    remove: (name: string) => `Remove ${name}`,
    addMore: '+ Add more',
    upload: 'Upload',
    uploading: 'Uploading…',
    errorExists: (path: string) => `"${path}" already exists in the project`,
    errorDuplicateInBatch: 'Duplicate path with another file in this batch',
  },
} as const;

/** Sidebar tabs (PROJECT / STATUS / SETTINGS / ABOUT sections). */
export const tabs = {
  project: {
    nameLabel: 'Project Name',
    docIdLabel: 'Index Document ID',
    copyDocIdTooltip: (docId: string) => `Click to copy: ${docId}`,
    copy: 'Copy',
    copied: 'Copied!',
    syncServerLabel: 'Sync Server',
    exportZip: 'Export ZIP',
    exportingZip: 'Exporting…',
    screenshot: '📸 Screenshot Preview',
    capturingScreenshot: 'Capturing…',
    errorExport: 'Export failed',
    errorNoPreview: 'Preview pane not found',
    errorScreenshot: 'Failed to capture screenshot. Please try again.',
  },
  status: {
    rendererLabel: 'Renderer',
    loadingWasm: 'Loading WASM…',
    ready: 'Ready',
    error: 'Error',
    collaboratorsLabel: 'Collaborators',
    noOthers: 'No other users connected',
    othersHere: (n: number) => `${n} other${n === 1 ? '' : 's'} here`,
  },
  settings: {
    scrollSync: 'Scroll sync',
    scrollSyncDescription: 'Sync scroll position between editor and preview',
    collapseErrorOverlay: 'Collapse error overlay',
    collapseErrorOverlayDescription:
      'Show errors as a small indicator instead of expanded panel',
    nestingCursor: 'Nesting cursor',
    nestingCursorDescription:
      'Descend into nested list/quote blocks; edit each level cleanly.',
    richText: 'Rich-text editor',
    richTextDescription:
      'Edit paragraphs and headings as formatted text (WYSIWYG) instead of raw markdown. Other blocks still use the plain text editor.',
    documentBranches: 'Document branches (experimental)',
    documentBranchesDescription:
      'Fork a private local branch of a document, compare it with main, and merge it back. Branches are not shared with collaborators.',
  },
  about: {
    tagline: 'A collaborative editor for Quarto projects.',
    linksLabel: 'Links',
    github: 'GitHub Repository',
    moreInfo: 'More Information',
    viewChangelog: 'View Changelog',
    unavailable: '(unavailable)',
    shortcutsLabel: 'Keyboard Shortcuts',
    buildInfoLabel: 'Build Info',
    commitLabel: 'commit',
    builtTooltip: (time: string, date: string) => `Built: ${time} · Commit date: ${date}`,
  },
} as const;

/** ViewToggleControl (markup / split / preview segmented control). */
export const viewToggle = {
  expandMarkup: 'Expand markup',
  markupView: 'Markup view',
  splitEqually: 'Split equally',
  splitView: 'Split view',
  expandPreview: 'Expand preview',
  previewView: 'Preview view',
} as const;

/** ReplayDrawer transport and overlays. */
export const replay = {
  title: 'Version history',
  collapse: 'Collapse replay',
  close: 'Close replay',
  closeTooltip: 'Close replay (Esc)',
  skipToStart: 'Skip to start',
  skipToStartTooltip: 'Skip to start (Home)',
  stepBackward: 'Step backward',
  stepBackwardTooltip: 'Step backward (←)',
  pause: 'Pause',
  pauseTooltip: 'Pause (Space)',
  play: 'Play',
  playTooltip: 'Play (Space)',
  stepForward: 'Step forward',
  stepForwardTooltip: 'Step forward (→)',
  skipToEnd: 'Skip to end',
  skipToEndTooltip: 'Skip to end (End)',
  playbackSpeed: 'Playback speed',
  playbackSpeedTooltip: 'Playback speed — cycles 1×, 2×, 4×',
  position: 'Replay position',
  restore: 'Restore this version',
  restoreTooltip: 'Replace the document with this version (history is preserved)',
  changeTooltip: (n: number) => `Change ${n}`,
  /** Header label for a step with no recorded timestamp. */
  unknown: 'unknown',
  /**
   * Header label for a step with no attribution key — the norm on
   * auth-less deployments (`--allow-insecure-auth` / local-prod) for
   * authorless changes (imports, CLI/MCP edits, pre-author history).
   * Matches the anonymous-name vocabulary (`generateAnonymousName`).
   */
  anonymous: 'anonymous',
} as const;

// Sign-in status line + button (projects-home top bar, connection status dialog).
export const signInStatus = {
  signedInAs: (email: string) => `Signed in as ${email}`,
  signOut: 'Sign out',
  sessionExpired: 'Your session expired — sign in again to resume syncing.',
};
