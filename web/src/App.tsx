import { useState, type ComponentType } from 'react';
import { Header, type NavItem } from './components/Header';
import { BrandProfileScreen } from './screens/BrandProfileScreen';
import { ConnectScreen } from './screens/ConnectScreen';
import { KnowledgeScreen } from './screens/KnowledgeScreen';
import { SettingsScreen } from './screens/SettingsScreen';
import { useT } from './i18n';
import { BrandProfileProvider } from './state/brandProfile';
import { useConnection } from './state/connection';

type ScreenId = 'knowledge' | 'brand' | 'settings';

interface Screen extends NavItem<ScreenId> {
  Component: ComponentType;
}

/** Screens shown after connecting. No client-side routing: the active one is state. */
const SCREENS: ReadonlyArray<Screen> = [
  { id: 'knowledge', labelKey: 'nav.knowledge', Component: KnowledgeScreen },
  { id: 'brand', labelKey: 'nav.brandProfile', Component: BrandProfileScreen },
  { id: 'settings', labelKey: 'nav.settings', Component: SettingsScreen },
];

export default function App() {
  const t = useT();
  const { connection, disconnect } = useConnection();
  const [active, setActive] = useState<ScreenId>('knowledge');

  const target = connection === null ? null : connection.baseUrl === '' ? t('nav.thisServer') : hostOf(connection.baseUrl);
  const screen = SCREENS.find((item) => item.id === active) ?? SCREENS[0];

  return (
    <div className="flex min-h-full flex-col">
      <Header items={SCREENS} active={active} onSelect={setActive} target={target} onDisconnect={disconnect} />
      {connection === null || screen === undefined ? (
        <ConnectScreen />
      ) : (
        // Mounted only while connected, so disconnecting also discards generated results.
        <BrandProfileProvider>
          <main className="mx-auto w-full max-w-5xl flex-1 px-4 py-8 sm:px-6">
            <screen.Component />
          </main>
        </BrandProfileProvider>
      )}
    </div>
  );
}

function hostOf(baseUrl: string): string {
  try {
    return new URL(baseUrl).host;
  } catch {
    return baseUrl;
  }
}
