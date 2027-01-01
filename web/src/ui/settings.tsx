// Settings: a list of pages, and the one that is open. Each page is a
// component of its own, in its area's file; adding one is adding a line to
// PAGES.

import { Bell, CircleUser, ChevronLeft, ChevronRight, Info, Keyboard, Link2, MapPin, Palette, Settings2, Timer, type LucideIcon } from 'lucide-preact';
import type { ComponentType } from 'preact';
import { AccountPage } from './account';
import { AboutPage } from './about';
import { AppearancePage } from './appearance';
import { ConditionsPage } from './conditions';
import { ConnectionsPage } from './connections';
import { FocusSettings } from './focus';
import { GeneralPage } from './general';
import { KeysPage } from './keys';
import { NotificationsPage } from './notifications';
import { usePhone } from './parts';
import { go } from './router';

export interface SettingsPage {
  /** In the address: `/settings/<id>`. */
  id: string;
  title: string;
  icon: LucideIcon;
  page: ComponentType;
}

/** In the order they are listed. */
export const PAGES: SettingsPage[] = [
  { id: 'account', title: 'Account', icon: CircleUser, page: AccountPage },
  { id: 'general', title: 'General', icon: Settings2, page: GeneralPage },
  { id: 'appearance', title: 'Appearance', icon: Palette, page: AppearancePage },
  { id: 'notifications', title: 'Notifications', icon: Bell, page: NotificationsPage },
  { id: 'focus', title: 'Focus', icon: Timer, page: FocusSettings },
  { id: 'conditions', title: 'Conditions', icon: MapPin, page: ConditionsPage },
  { id: 'connections', title: 'Connections', icon: Link2, page: ConnectionsPage },
  { id: 'keys', title: 'Keys', icon: Keyboard, page: KeysPage },
  { id: 'about', title: 'About', icon: Info, page: AboutPage },
];

export function SettingsView(props: { page?: string }) {
  const phone = usePhone();
  const named = PAGES.find((page) => page.id === props.page);
  // A computer always has a page beside the list; a phone starts with the list.
  const open = named ?? (phone ? undefined : PAGES[0]);
  const list = (
    <nav class="settings-list" aria-label="Settings">
      {PAGES.map(({ icon: Icon, ...page }) => (
        <button
          key={page.id}
          type="button"
          class="side-item"
          aria-current={page.id === open?.id ? 'page' : undefined}
          onClick={() => go({ at: 'settings', page: page.id })}
        >
          <Icon size={16} aria-hidden="true" />
          <span class="side-name">{page.title}</span>
          {phone ? <ChevronRight size={16} aria-hidden="true" /> : null}
        </button>
      ))}
    </nav>
  );
  if (!open) return list;
  const Page = open.page;
  return (
    <div class="settings">
      {phone ? (
        <button
          type="button"
          class="button settings-back"
          onClick={() => go({ at: 'settings' })}
        >
          <ChevronLeft size={16} aria-hidden="true" />
          Settings
        </button>
      ) : (
        list
      )}
      <div class="settings-page">
        <h2>{open.title}</h2>
        <Page />
      </div>
    </div>
  );
}
