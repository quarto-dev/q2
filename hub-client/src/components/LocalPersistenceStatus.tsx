import { useSyncExternalStore } from 'react';
import { persistenceReporter } from '../services/indexedDbPersistence';

export default function LocalPersistenceStatus({
  saving = false,
  showStorageNotice = true,
}: {
  saving?: boolean;
  showStorageNotice?: boolean;
}) {
  const failure = useSyncExternalStore(
    persistenceReporter.subscribe,
    persistenceReporter.getSnapshot,
    () => null,
  );

  if (!showStorageNotice && !failure) return null;

  return (
    <aside className="local-persistence-status" aria-label="Local persistence status">
      {showStorageNotice && (
        <>
          <strong>{saving ? 'Saving in this browser…' : 'Stored in this browser'}</strong>
          <span>Keep a ZIP backup of projects you cannot afford to lose.</span>
        </>
      )}
      {failure && (
        <p role="alert">
          Recent changes may not survive reload. Export a ZIP or document rescue copy now.
          {' '}{failure.error instanceof Error ? failure.error.message : String(failure.error)}
        </p>
      )}
    </aside>
  );
}
