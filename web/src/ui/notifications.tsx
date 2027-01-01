import { askPermission, usePermission } from './notify';

/** Whether this browser may show notifications, and the button that asks. */
export function NotificationsPage() {
  const allowed = usePermission();
  if (allowed === 'unsupported') {
    return <p class="quiet">This browser can’t show notifications.</p>;
  }
  if (allowed === 'denied') {
    return (
      <p class="quiet">
        Notifications from Takt are blocked. Allow them in this browser’s settings for the site.
      </p>
    );
  }
  if (allowed === 'granted') {
    return <p class="quiet">This browser can show Takt’s notifications while Takt is open.</p>;
  }
  return (
    <button type="button" class="button primary" onClick={() => void askPermission()}>
      Allow notifications
    </button>
  );
}
