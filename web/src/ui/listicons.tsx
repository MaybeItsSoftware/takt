// A list's colour, which syncs, and its icon, which is this browser's own,
// as the Mac's icons are the Mac's.

import {
  Book,
  Briefcase,
  CalendarDays,
  Dumbbell,
  Gamepad2,
  GraduationCap,
  Hammer,
  Heart,
  House,
  Inbox,
  Leaf,
  Lightbulb,
  List,
  Music,
  Plane,
  Sailboat,
  ShoppingCart,
  Star,
  Users,
} from 'lucide-preact';
import { Dot } from './parts';
import { usePreference } from './preferences';

/** The iPhone's colours (Design/Theme.swift, `ListColor`). */
export const COLORS: [string, string][] = [
  ['Azure', '#007fff'],
  ['Emerald', '#4cc38e'],
  ['Raspberry', '#d62246'],
  ['Amber', '#ffbf00'],
  ['Purple', '#7a4de8'],
  ['Pink', '#ff88dc'],
  ['Orange', '#ff6b2b'],
  ['Grape', '#444054'],
];

export const ICONS: Record<string, typeof List> = {
  List,
  Inbox,
  Work: Briefcase,
  Study: GraduationCap,
  Projects: Hammer,
  Home: House,
  Health: Heart,
  Fitness: Dumbbell,
  Reading: Book,
  Music,
  Sailing: Sailboat,
  Goals: Star,
  People: Users,
  Plans: CalendarDays,
  Ideas: Lightbulb,
  Habits: Leaf,
  Travel: Plane,
  Fun: Gamepad2,
  Shopping: ShoppingCart,
};

export const useIcons = () => usePreference<Record<string, string>>('icons', {});

/** What stands before a list's name: its icon in its colour, or a dot. */
export function ListMark(props: { id: string; color: string | null; inbox?: boolean }) {
  const [icons] = useIcons();
  const Drawn = ICONS[icons[props.id]] ?? (props.inbox ? Inbox : null);
  return Drawn ? (
    <Drawn size={16} style={props.color ? { color: props.color } : undefined} />
  ) : (
    <Dot color={props.color} />
  );
}
