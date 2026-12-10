/**
 * Dev-only component gallery (#/dev/gallery): every design-system primitive
 * in its meaningful states, in both themes, covered by the Playwright
 * visual baselines and the menu keyboard-interaction spec. This is the
 * drift-prevention counterpart to lint:css — a new component belongs here
 * before it ships (see hub-client/design-system.md).
 *
 * Layout uses inline styles (out of lint:css scope, like DevTokensPage);
 * the primitives themselves use their real classes from ui.css.
 *
 * Phase 1 deliverable of the UI/UX modernization plan (bd-iguk0hpd).
 */

import React, { useState } from 'react';
import { Menu, MenuItem, MenuDivider, MenuLabel, MenuSubmenu } from './Menu';
import Tooltip from './Tooltip';
import Toast from './Toast';
import { Q2DebugIframe } from './render/q2-debug/Q2DebugIframe';
import SplitFrame from './SplitFrame';
import ConfirmDialog from './ConfirmDialog';
import FileActionErrorNotification from './FileActionErrorNotification';
import FileActionHostFixture from '../embed/FileActionHostFixture';
import { PartPlaceholder } from '../embed/ProjectPart';
import { ProjectConnectionStatus, ProjectSyncStatus } from '../embed/parts';
import { ProjectProvider } from '../embed/ProjectProvider';
import type { ProjectConnection } from '../embed/useProjectConnection';
import './notifications.css';
import {
  FilePlusIcon,
  UploadIcon,
  PrintIcon,
  SwitchIcon,
  ShareIcon,
  PreviewIcon,
  ForkIcon,
  PeekIcon,
  PeopleIcon,
  SortIcon,
  MoreIcon,
  PanelLeftIcon,
  LayoutMarkupIcon,
  LayoutSplitIcon,
  LayoutPreviewIcon,
  CommentsExpandIcon,
  CommentsShowIcon,
  CommentsHideIcon,
  HistoryIcon,
  ChevronDownIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  SkipBackIcon,
  PlayIcon,
  PauseIcon,
  SkipForwardIcon,
  XIcon,
  UndoIcon,
  FileTextIcon,
  GearIcon,
  ImageFileIcon,
  QmdFileIcon,
  QuartoFolderIcon,
} from './icons';
import '../ui.css';

const galleryDebugAst = JSON.stringify({
  'pandoc-api-version': [1, 23, 1],
  meta: {},
  blocks: [{ t: 'Para', c: [{ t: 'Str', c: 'Debug renderer content' }] }],
});

const galleryConnection: ProjectConnection = {
  project: {
    id: 'gallery-project',
    indexDocId: 'gallery-project-index',
    syncServer: '/ws',
    description: 'Gallery project',
    createdAt: '2026-12-09T00:00:00.000Z',
    lastAccessed: '2026-12-09T00:00:00.000Z',
  },
  files: [{ path: 'index.qmd', docId: 'gallery-index' }],
  folders: [],
  fileContents: new Map([['index.qmd', '# Gallery']]),
  binaryFileVersions: new Map(),
  identities: {},
  captures: {},
  isOnline: true,
  error: null,
};

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section style={{ marginBottom: 'var(--space-6)' }}>
      <h2
        style={{
          fontSize: 'var(--text-lg)',
          color: 'var(--text-primary)',
          margin: `0 0 var(--space-3)`,
        }}
      >
        {title}
      </h2>
      {children}
    </section>
  );
}

function Row({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div
      style={{
        display: 'flex',
        alignItems: 'center',
        gap: 'var(--space-3)',
        marginBottom: 'var(--space-2)',
      }}
    >
      <span
        style={{
          width: 140,
          flexShrink: 0,
          fontSize: 'var(--text-sm)',
          color: 'var(--text-secondary)',
        }}
      >
        {label}
      </span>
      <div style={{ display: 'flex', alignItems: 'center', gap: 'var(--space-2)' }}>{children}</div>
    </div>
  );
}

/** Menu demo: a menu-button opening the shared Menu, exercising a strong
 *  item, a submenu, a hint, a divider, and a danger item. */
function MenuDemo() {
  const [open, setOpen] = useState(false);
  const [lastAction, setLastAction] = useState('(none)');
  const triggerRef = React.useRef<HTMLButtonElement>(null);
  const pick = (action: string) => () => setLastAction(action);
  return (
    <div style={{ display: 'flex', alignItems: 'center', gap: 'var(--space-3)' }}>
      <div className="qh-menu-anchor">
        <button
          ref={triggerRef}
          className="qh-btn outline"
          aria-haspopup="menu"
          aria-expanded={open}
          onClick={() => setOpen((v) => !v)}
        >
          Gallery menu ▾
        </button>
        {open && (
          <Menu
            onClose={() => setOpen(false)}
            triggerRef={triggerRef}
            aria-label="Gallery actions"
          >
            <MenuLabel>GALLERY</MenuLabel>
            <MenuItem strong onSelect={pick('open')}>
              Open
            </MenuItem>
            <MenuSubmenu label="Move to">
              <MenuItem onSelect={pick('move-alpha')}>Alpha</MenuItem>
              <MenuItem onSelect={pick('move-beta')}>Beta</MenuItem>
            </MenuSubmenu>
            <MenuItem hint="⌘C" keepOpen onSelect={pick('copy')}>
              Copy link
            </MenuItem>
            <MenuItem subtext="A fresh copy, no history" onSelect={pick('duplicate')}>
              Duplicate
            </MenuItem>
            <MenuItem disabled onSelect={pick('disabled')}>
              Unavailable action
            </MenuItem>
            <MenuDivider />
            <MenuItem danger subtext="Cannot be undone" onSelect={pick('delete')}>
              Delete
            </MenuItem>
          </Menu>
        )}
      </div>
      <span
        data-testid="menu-last-action"
        style={{ fontSize: 'var(--text-sm)', color: 'var(--text-secondary)' }}
      >
        Last action: {lastAction}
      </span>
    </div>
  );
}

function ConfirmDialogDemo() {
  const [kind, setKind] = useState<'success' | 'pending' | 'failure' | null>(null);
  return (
    <Row label="destructive action">
      <button className="qh-btn outline" onClick={() => setKind('success')}>Confirm delete</button>
      <button className="qh-btn outline" onClick={() => setKind('pending')}>Pending confirmation</button>
      <button className="qh-btn outline" onClick={() => setKind('failure')}>Failed confirmation</button>
      {kind !== null && (
        <ConfirmDialog
          title="Delete chapter.qmd?"
          body="This action cannot be undone."
          onClose={() => setKind(null)}
          onConfirm={async () => {
            if (kind === 'failure') throw new Error('The file could not be deleted.');
            if (kind === 'pending') await new Promise((resolve) => setTimeout(resolve, 1000));
          }}
        />
      )}
    </Row>
  );
}

function ErrorNotificationDemo() {
  const [dismissed, setDismissed] = useState<string[]>([]);
  const messages = [
    { id: 'move', message: 'Could not move chapter.qmd.', count: 1 },
    { id: 'upload', message: 'Could not upload diagram.png.', count: 3 },
  ].filter((notification) => !dismissed.includes(notification.id));
  return (
    <>
      <Row label="persistent errors">
        <button className="qh-btn outline" onClick={() => setDismissed([])}>Reset error notifications</button>
      </Row>
      <div className="qh-scope file-action-notifications" data-testid="gallery-error-notifications">
        {messages.map((notification) => (
          <FileActionErrorNotification
            key={notification.id}
            message={notification.message}
            count={notification.count}
            onDismiss={() => setDismissed((current) => [...current, notification.id])}
          />
        ))}
      </div>
    </>
  );
}

export default function DevGalleryPage() {
  const [inputValue, setInputValue] = useState('Editable text');
  return (
    <div
      className="dev-gallery-page"
      style={{
        padding: 'var(--space-5)',
        maxWidth: 900,
        background: 'var(--page-bg)',
        color: 'var(--text-primary)',
        minHeight: '100vh',
      }}
    >
      <h1
        style={{
          fontSize: 'var(--text-xl)',
          color: 'var(--text-primary)',
          margin: `0 0 var(--space-5)`,
        }}
      >
        Component gallery
      </h1>

      <Section title="Buttons">
        <Row label="variants">
          <button className="qh-btn">Default</button>
          <button className="qh-btn primary">Primary</button>
          <button className="qh-btn outline">Outline</button>
          <button className="qh-btn danger">Danger</button>
          <button className="qh-btn ghost-accent">Ghost accent</button>
        </Row>
        <Row label="small">
          <button className="qh-btn small">Small</button>
          <button className="qh-btn small outline">Small outline</button>
        </Row>
        <Row label="disabled">
          <button className="qh-btn primary" disabled>
            Primary
          </button>
          <button className="qh-btn outline" disabled>
            Outline
          </button>
        </Row>
        <Row label="link buttons">
          <button className="qh-link">Link action</button>
          <button className="qh-link muted">Muted</button>
          <button className="qh-link danger">Danger</button>
        </Row>
      </Section>

      <Section title="Icon buttons">
        <Row label="default / boxed">
          <button className="qh-icon-btn" aria-label="Share">
            <ShareIcon />
          </button>
          <button className="qh-icon-btn boxed" aria-label="Switch project">
            <SwitchIcon />
          </button>
          <button className="qh-icon-btn" disabled aria-label="Disabled">
            <PrintIcon />
          </button>
        </Row>
      </Section>

      <Section title="Menu">
        <MenuDemo />
      </Section>

      <Section title="Tooltip">
        <Row label="hover / focus">
          <Tooltip content="Styled tooltip — 400ms on hover, instant on focus">
            <button className="qh-btn outline">Hover or focus me</button>
          </Tooltip>
        </Row>
      </Section>

      <Section title="Split frame">
        <div
          style={{
            display: 'flex',
            height: 160,
            overflow: 'hidden',
            border: '1px solid var(--border-color)',
            borderRadius: 'var(--radius-md)',
          }}
        >
          <SplitFrame
            left={
              <div style={{ flex: 1, display: 'grid', placeItems: 'center', background: 'var(--editor-bg)' }}>
                Document pane
              </div>
            }
            right={
              <div style={{ flex: 1, display: 'grid', placeItems: 'center', background: 'var(--bg-modal)' }}>
                Preview pane
              </div>
            }
          />
        </div>
      </Section>

      <Section title="File sidebar">
        <div style={{ height: 260, overflow: 'auto', border: '1px solid var(--border-color)' }}>
          <FileActionHostFixture variant="sidebar" />
        </div>
      </Section>

      <Section title="Project editor composition">
        <div
          data-testid="gallery-project-editor"
          style={{ height: 600, overflow: 'auto', border: '1px solid var(--border-color)' }}
        >
          <FileActionHostFixture variant="editor" />
        </div>
      </Section>

      <Section title="Selective project sidebar">
        <div
          data-testid="gallery-custom-sidebar"
          style={{ height: 300, overflow: 'auto', border: '1px solid var(--border-color)' }}
        >
          <FileActionHostFixture variant="custom" />
        </div>
      </Section>

      <Section title="Project part states">
        <div data-testid="gallery-project-parts">
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3, 1fr)', gap: 'var(--space-3)', height: 100 }}>
            <PartPlaceholder part="document" state="connecting" />
            <PartPlaceholder part="preview" state="error" />
            <PartPlaceholder part="outline" state="empty" />
          </div>
          <div
            data-testid="gallery-connection-status"
            aria-label="Connection status example"
            tabIndex={0}
            style={{ height: 280, marginTop: 'var(--space-4)', overflow: 'auto' }}
          >
            <ProjectProvider connection={galleryConnection}>
              <ProjectConnectionStatus />
            </ProjectProvider>
          </div>
        </div>
      </Section>

      <Section title="Audited production parts">
        <div data-testid="gallery-production-parts">
          <div data-testid="gallery-inline-production-parts">
            <Row label="toast">
              <Toast message="Gallery changes saved." visible onHide={() => undefined} duration={60_000} />
            </Row>
            <Row label="sync status">
              <ProjectProvider connection={galleryConnection}>
                <ProjectSyncStatus scope="document" verbose />
              </ProjectProvider>
            </Row>
          </div>
          <div style={{ height: 160, border: '1px solid var(--border-color)' }}>
            <Q2DebugIframe astJson={galleryDebugAst} currentFilePath="index.qmd" setAst={() => undefined} />
          </div>
        </div>
      </Section>

      <Section title="Confirmation dialog">
        <ConfirmDialogDemo />
      </Section>

      <Section title="Error notifications">
        <ErrorNotificationDemo />
      </Section>

      <Section title="Form controls">
        <Row label="text input">
          <input
            className="qh-input"
            style={{ maxWidth: 260 }}
            value={inputValue}
            onChange={(e) => setInputValue(e.target.value)}
            aria-label="Example input"
          />
        </Row>
        <Row label="select">
          <select className="qh-input" style={{ maxWidth: 260 }} aria-label="Example select">
            <option>First option</option>
            <option>Second option</option>
          </select>
        </Row>
        <Row label="disabled">
          <input
            className="qh-input"
            style={{ maxWidth: 260 }}
            defaultValue="Disabled input"
            disabled
            aria-label="Disabled example"
          />
        </Row>
        <Row label="invalid">
          <span style={{ display: 'flex', flexDirection: 'column', gap: 4, maxWidth: 260 }}>
            <input
              className="qh-input"
              aria-invalid="true"
              aria-describedby="gallery-input-error"
              defaultValue="bad value"
              aria-label="Invalid example"
            />
            <span
              id="gallery-input-error"
              style={{ fontSize: 'var(--text-sm)', color: 'var(--error-text)' }}
            >
              Error text wired via aria-describedby.
            </span>
          </span>
        </Row>
      </Section>

      <Section title="Icons">
        <Row label="file icons">
          <div data-testid="gallery-audited-icons" style={{ display: 'flex', gap: 'var(--space-2)' }}>
            <FileTextIcon />
            <GearIcon />
            <ImageFileIcon />
            <QmdFileIcon />
            <QuartoFolderIcon />
          </div>
        </Row>
        <Row label="stroke icons">
          <FilePlusIcon />
          <UploadIcon />
          <PrintIcon />
          <SwitchIcon />
          <ShareIcon />
          <PreviewIcon />
          <ForkIcon />
          <PeekIcon />
          <PeopleIcon />
          <SortIcon />
          <MoreIcon />
          <PanelLeftIcon />
        </Row>
        <Row label="replay drawer">
          <HistoryIcon />
          <ChevronDownIcon />
          <ChevronLeftIcon />
          <ChevronRightIcon />
          <SkipBackIcon />
          <PlayIcon />
          <PauseIcon />
          <SkipForwardIcon />
          <XIcon />
          <UndoIcon />
        </Row>
        <Row label="pictograms">
          <LayoutMarkupIcon />
          <LayoutSplitIcon />
          <LayoutPreviewIcon />
          <CommentsExpandIcon />
          <CommentsShowIcon />
          <CommentsHideIcon />
        </Row>
      </Section>
    </div>
  );
}
