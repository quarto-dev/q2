import { useEffect, useState } from 'react';
import { fetchPreviewSessionConfig, type PreviewSessionConfig } from '../services/previewConfig';

export function usePreviewSession(enabled = true): PreviewSessionConfig | null {
  const [config, setConfig] = useState<PreviewSessionConfig | null>(null);

  useEffect(() => {
    if (!enabled) return;
    let cancelled = false;
    void fetchPreviewSessionConfig().then((fetched) => {
      if (!cancelled && fetched) setConfig(fetched);
    });
    return () => {
      cancelled = true;
    };
  }, [enabled]);

  return enabled ? config : null;
}
