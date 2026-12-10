import { usePreference } from '../hooks/usePreference';
import SettingsTab from '../components/tabs/SettingsTab';
import './ProjectPart.css';

export function ProjectSettings() {
  const [scrollSync, setScrollSync] = usePreference('scrollSyncEnabled');
  return (
    <div className="qh-scope project-settings">
      <SettingsTab scrollSyncEnabled={scrollSync} onScrollSyncChange={setScrollSync} />
    </div>
  );
}
