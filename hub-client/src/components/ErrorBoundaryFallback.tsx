export default function ErrorBoundaryFallback({ error, onReset }: { error: Error; onReset: () => void }) {
  return (
    <div
      role="alert"
      style={{
        padding: '24px',
        margin: '16px',
        backgroundColor: 'var(--error-bg-subtle)',
        border: '1px solid var(--diagnostics-border)',
        borderRadius: '6px',
        fontFamily: 'system-ui, sans-serif',
        fontSize: '14px',
        color: 'var(--error-text)',
      }}
    >
      <h3 style={{ margin: '0 0 8px 0' }}>Something went wrong</h3>
      <p style={{ margin: '0 0 12px 0' }}>{error.message}</p>
      <div style={{ display: 'flex', gap: '8px' }}>
        <button className="qh-btn outline" onClick={onReset}>Try again</button>
        <button className="qh-btn outline" onClick={() => window.location.reload()}>Reload</button>
      </div>
    </div>
  );
}
