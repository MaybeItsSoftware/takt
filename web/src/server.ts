// Which server this browser syncs with: Takt's, or one of the person's own
// (docs/self-hosting.md). Chosen before signing in; changing it starts afresh.

export interface Server {
  sync: string;
  auth: string;
  /** What a hosted Supabase asks for. Made to be public; never a secret one. */
  key?: string;
}

const tidy = (address: string) => address.trim().replace(/\/+$/, '');

export const TAKTS: Server = {
  sync: tidy(import.meta.env.VITE_SYNC_URL as string),
  auth: tidy(import.meta.env.VITE_AUTH_URL as string),
};

const KEPT = 'takt.server';

export function ownServer(): Server | null {
  try {
    return JSON.parse(localStorage.getItem(KEPT) ?? 'null') as Server | null;
  } catch {
    return null;
  }
}

export const server = (): Server => ownServer() ?? TAKTS;

/** Keeps the choice and starts again with it. Other tabs do as they hear. */
export function chooseServer(next: Server | null): void {
  if (next) localStorage.setItem(KEPT, JSON.stringify(next));
  else localStorage.removeItem(KEPT);
  location.reload();
}

/** What is wrong with what was typed, or the server it names. */
export function readServer(typed: {
  sync: string;
  auth: string;
  key: string;
}): Server | { problem: string } {
  const [sync, auth, key] = [tidy(typed.sync), tidy(typed.auth), typed.key.trim()];
  for (const address of [sync, auth]) {
    let url: URL;
    try {
      url = new URL(address);
    } catch {
      return { problem: 'Write each address in full, such as https://takt.example.com.' };
    }
    const here = ['localhost', '127.0.0.1'].includes(url.hostname);
    if (url.protocol !== 'https:' && !(url.protocol === 'http:' && here)) {
      return { problem: 'The addresses have to start with https://.' };
    }
  }
  if (/^sb_secret_/.test(key)) {
    return { problem: 'That is the secret key. Use the publishable one.' };
  }
  return key ? { sync, auth, key } : { sync, auth };
}

addEventListener('storage', ({ key }) => key === KEPT && location.reload());
