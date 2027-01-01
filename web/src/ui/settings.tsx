import { ConditionsPage } from './conditions';

export function SettingsView(props: { page?: string }) {
  if (props.page === 'conditions') return <ConditionsPage />;
  return null;
}
