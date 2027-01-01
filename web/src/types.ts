// The shapes the engine's views answer with (engine/src/views.rs).

export interface Needs {
  away: boolean;
  names: string[];
}

export interface Row {
  id: string;
  title: string;
  status: 'open' | 'completed' | 'cancelled';
  parentId: string | null;
  listId: string;
  listName: string | null;
  listColor: string | null;
  isList: boolean;
  hasNotes: boolean;
  dueAtMs: number | null;
  dueDay: string | null;
  startAtMs: number | null;
  estimateSeconds: number | null;
  priority: number | null;
  tags: string[];
  repeats: boolean;
  waitingOn: string | null;
  blocked: boolean;
  daily: boolean;
  dailyDone: boolean | null;
  timesTarget: number | null;
  timesDone: number | null;
}

export interface OutlineRow extends Row {
  depth: number;
  hasChildren: boolean;
  children: number;
  childrenDone: number;
  startsLater: boolean;
  /** Starts its siblings' blocked ones, or the ones still to start. */
  heading: 'blocked' | 'later' | null;
}

export interface Outline {
  title: string;
  root: string | null;
  rows: OutlineRow[];
}

export interface Card extends Row {
  children: number;
  childrenDone: number;
  /** Everything under it, its own subtasks at depth 0. */
  beneath: (Row & { depth: number })[];
}

export interface Column {
  id: string;
  title: string;
  rule: boolean;
  cards: Card[];
}

export interface Board {
  title: string;
  key: string;
  root: string | null;
  columns: Column[];
}

export interface DailyProgress {
  dailyId: string;
  secondsLogged: number;
  targetSeconds: number | null;
  timesDone: number;
  recent: number[] | null;
  metricUnit: string | null;
  metricDone: number | null;
  metricTarget: number | null;
  latestMetric: number | null;
}

export interface TodayRow extends Row {
  reason: string;
  explanation: string | null;
  needs: Needs[] | null;
  loggedSeconds: number;
  progress?: DailyProgress;
}

export interface Forecast {
  estimatedSeconds: number;
  loggedSeconds: number;
  remainingSeconds: number;
  unestimatedCount: number;
  finishAtMs: number | null;
}

export interface Timer {
  sessionId: string;
  blockId: string | null;
  taskId: string | null;
  title: string | null;
  onBreak: boolean;
  paused: boolean;
  elapsedSeconds: number;
  workSeconds: number;
  breakSeconds: number;
  breakEndsAtMs: number | null;
  openEnded: boolean;
  queued: number;
  queue: { id: string; title: string; plannedSeconds: number | null; openEnded: boolean }[];
  asOfMs: number;
}

/** Why a task can't be worked on now. */
export type Objection =
  | { kind: 'startsLater'; atMs: number }
  | { kind: 'conditions'; needs: Needs[] }
  | { kind: 'time'; seconds: number }
  | { kind: 'needsEstimate' | 'expired' | 'dailyNotScheduled' | 'dailyMet' | 'unavailable' };

export interface FocusRow extends Row {
  suggestedSeconds: number;
  loggedSeconds: number;
  pinned: boolean;
}

export interface FocusDay {
  timer: Timer | null;
  ladder: (FocusRow & { reason: string; explanation: string | null; met: Needs[] })[];
  blocked: (FocusRow & { objections: Objection[] })[];
  pinned: boolean;
  points: { today: number };
  context: {
    mode: 'progress' | 'finish';
    untilMs: number | null;
    /** Said on an earlier day. */
    stale: boolean;
    suggested: string[];
    sections: {
      title: string;
      /** Only one holds at a time. */
      one: boolean;
      items: {
        id: string;
        name: string;
        on: boolean;
        off: boolean;
        device: boolean;
        from: string[];
      }[];
    }[];
  };
}

export interface FinishedRow extends Row {
  completedAtMs: number | null;
}

export interface ReviewDay {
  startMs: number;
  endMs: number;
  lanes: number;
  totalSeconds: number;
  points: number;
  blocks: {
    id: string;
    taskId: string | null;
    title: string;
    seconds: number;
    endedAtMs: number;
    live: boolean;
    offsetMinutes: number;
    minutes: number;
    lane: number;
    hue: number | null;
  }[];
  tasks: { taskId: string | null; title: string; seconds: number; blocks: number }[];
  finished: FinishedRow[];
}

export interface ReviewProgress {
  days: { startMs: number; finished: number; added: number; focusMinutes: number }[];
  finished: number;
  added: number;
  focusMinutes: number;
  bestDay: number | null;
  pointsToday: number;
  pointsWeek: number;
  pointsEver: number;
  weekFinished: number;
  weekSeconds: number;
}

export interface FinishedDay {
  startMs: number;
  kind: 'today' | 'yesterday' | 'earlier';
  rows: FinishedRow[];
}

export interface Today {
  sections: { kind: string; title: string; rows: TodayRow[] }[];
  forecast: Forecast;
  timer: Timer | null;
  dailies: TodayRow[];
  ladder: TodayRow[];
  ruledOut: TodayRow[];
  done: TodayRow[];
  holding: string[];
}

export interface ListItem {
  id: string;
  name: string;
  color: string | null;
  folderId: string | null;
  inbox: boolean;
  open: number;
  shared: boolean;
  /** Shared by this account, rather than with it. */
  owned: boolean;
}

export interface NestedItem {
  id: string;
  name: string;
  listId: string;
  depth: number;
  open: number;
  pinned: boolean;
  done: boolean;
}

export interface Sidebar {
  folders: { id: string; name: string; parentId: string | null }[];
  lists: ListItem[];
  nested: NestedItem[];
  /** Prioritised lists, the most important first. */
  priorities: string[];
  /** How many are archived or completed. */
  shelved: number;
  filters: { id: string; name: string; color: string | null }[];
  undo: string | null;
  redo: string | null;
}

export interface TaskDetail extends Row {
  notes: string;
  repeat: string | null;
  plannedToday: boolean;
  needs: Needs[];
  parent: { id: string; title: string } | null;
  subtasks: Row[];
  links: { url: string; title: string }[];
  waitsFor: { id: string; title: string }[];
  dailyPlan: {
    id: string;
    weekdays: number[];
    intervalDays: number | null;
    targetSeconds: number | null;
    metricUnit: string | null;
    recent: number[] | null;
  } | null;
}

export type Scope =
  | { kind: 'everything' }
  | { kind: 'list'; listId: string; entered?: string }
  | { kind: 'filter'; id: string };
