// What the page and the worker say to each other.

/** A call that was understood and refused, with words for the person. */
export class Refusal extends Error {
  constructor(
    readonly code: string,
    message: string,
  ) {
    super(message);
  }
}

export type Phase =
  /** Finding out whether anyone is signed in here. */
  | 'opening'
  | 'signedOut'
  /** The session ended by itself; what was here is kept for signing in again. */
  | 'sessionEnded'
  | 'syncing'
  | 'idle'
  | 'offline'
  | 'failed'
  | 'needsSubscription';

export interface Status {
  phase: Phase;
  email: string | null;
  /** What went wrong, for `offline` and `failed`. */
  problem: string | null;
  /** Whether the account's tasks are here to draw. */
  ready: boolean;
  /** Edits made here that the server hasn't got yet. */
  unsent: boolean;
  /** False in a browser that stores nothing: unsent edits go with the tab. */
  lasting: boolean;
  /** Opened from a password-reset link: a new password comes next. */
  choosePassword: boolean;
}

export const OPENING: Status = {
  phase: 'opening',
  email: null,
  problem: null,
  ready: false,
  unsent: false,
  lasting: true,
  choosePassword: false,
};

export interface Call {
  id: number;
  method: string;
  args: unknown;
}

export interface Reply {
  id: number;
  ok?: unknown;
  error?: { code: string; message: string };
}

/** News from whichever tab holds the workspace, to every tab. */
export type News =
  | { news: 'status'; status: Status }
  /** The workspace changed: whatever is drawn should be read again. */
  | { news: 'changed' }
  /** A newer build of the app was opened in another tab. */
  | { news: 'outdated' };
