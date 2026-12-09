import { usePreference } from '../hooks/usePreference';
import SettingsTab from '../components/tabs/SettingsTab';

export function ProjectSettings() {
  const [scrollSync, setScrollSync] = usePreference('scrollSyncEnabled');
  return <SettingsTab scrollSyncEnabled={scrollSync} onScrollSyncChange={setScrollSync} />;
}
