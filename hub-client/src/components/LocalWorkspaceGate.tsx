import { useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import LoadingIndicator from './Loading';

interface LocalWorkspaceGateProps {
  children: ReactNode;
}

type GateStatus = 'acquiring' | 'acquired' | 'refused' | 'unsupported' | 'error';

interface LockSession {
  active: boolean;
  release?: () => void;
}

function GateMessage({ title, explanation }: { title: string; explanation: string }) {
  return (
    <main
      role="alert"
      style={{
        minHeight: '100dvh',
        boxSizing: 'border-box',
        display: 'grid',
        placeContent: 'center',
        padding: '40px 20px',
        background: 'var(--bg-page)',
        color: 'var(--text-primary)',
      }}
    >
      <section style={{ maxWidth: '520px' }}>
        <h1 style={{ margin: '0 0 12px', fontSize: '24px' }}>{title}</h1>
        <p style={{ margin: 0, color: 'var(--text-secondary)', lineHeight: 1.6 }}>{explanation}</p>
      </section>
    </main>
  );
}

export default function LocalWorkspaceGate({ children }: LocalWorkspaceGateProps) {
  const [status, setStatus] = useState<GateStatus>(() =>
    typeof navigator === 'undefined' || !navigator.locks ? 'unsupported' : 'acquiring',
  );
  const sessionRef = useRef<LockSession | null>(null);

  useEffect(() => {
    const locks = navigator.locks;
    if (!locks) return;

    let session = sessionRef.current;
    if (session) {
      session.active = true;
    } else {
      session = { active: true };
      sessionRef.current = session;
      const currentSession = session;

      try {
        // Web Locks rejects signal + ifAvailable; the stale-session guard cancels a pending callback.
        const request = locks.request(
          'q2-local-editor',
          {
            mode: 'exclusive',
            ifAvailable: true,
          },
          (lock) => {
            if (!currentSession.active) return;
            if (lock === null) {
              setStatus('refused');
              return;
            }
            setStatus('acquired');
            return new Promise<void>((resolve) => {
              currentSession.release = resolve;
            });
          },
        );
        void request.catch(() => {
          if (currentSession.active) setStatus('error');
        });
      } catch {
        if (currentSession.active) setStatus('error');
      }
    }

    return () => {
      const currentSession = session;
      currentSession.active = false;
      // StrictMode replays effects synchronously; defer teardown so the replay does not refuse its own held lock.
      queueMicrotask(() => {
        if (currentSession.active) return;
        currentSession.release?.();
        if (sessionRef.current === currentSession) sessionRef.current = null;
      });
    };
  }, []);

  if (status === 'acquired') return children;

  if (status === 'acquiring') {
    return <LoadingIndicator label="Opening local workspace…" />;
  }

  if (status === 'refused') {
    return (
      <GateMessage
        title="Quarto is already open in another tab"
        explanation="Only one tab can edit this browser’s local workspace at a time. Close the other tab, then reload this tab. This prevents tabs from overwriting each other’s projects."
      />
    );
  }

  if (status === 'unsupported') {
    return (
      <GateMessage
        title="This browser does not support the local workspace"
        explanation="Quarto needs the Web Locks API to prevent multiple tabs from overwriting the same projects. Use a current version of Chrome, Edge, Firefox, or Safari."
      />
    );
  }

  return (
    <GateMessage
      title="Quarto could not open the local workspace"
      explanation="The browser’s single-tab lock request failed. Reload this tab to try again. Your workspace has not been opened."
    />
  );
}
