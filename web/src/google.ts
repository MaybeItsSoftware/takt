// Asking Google for leave to read and write calendars, in a window of its
// own. Google sends it back to public/google.html, which passes it on here.
// Nothing but this page sees it: there is no server in between to keep a
// longer one, so it lasts an hour and is then asked for again.

const CLIENT = import.meta.env.VITE_GOOGLE_CLIENT_ID as string | undefined;
const SCOPES = [
  'https://www.googleapis.com/auth/calendar.events',
  'https://www.googleapis.com/auth/calendar.readonly',
];

/** Whether this site has been given a Google client to ask as. */
export const googleSetUp = Boolean(CLIENT);

const WAIT = 5 * 60_000;

/** From a press of a button only: browsers stop any other window. */
export function askGoogle(email: string | null): Promise<{ accessToken: string; expiresAt: number }> {
  const state = crypto.randomUUID();
  const query = new URLSearchParams({
    client_id: CLIENT ?? '',
    redirect_uri: `${location.origin}/google.html`,
    response_type: 'token',
    scope: SCOPES.join(' '),
    include_granted_scopes: 'true',
    state,
    ...(email ? { login_hint: email } : {}),
  });
  const opened = window.open(
    `https://accounts.google.com/o/oauth2/v2/auth?${query}`,
    'takt-google',
    'popup,width=500,height=680',
  );
  return new Promise((resolve, reject) => {
    if (!opened) return reject(new Error('The browser stopped Google’s window from opening.'));
    // Google cuts the window off from the page that opened it, so it answers
    // over a channel, which only this origin's pages can use.
    const channel = new BroadcastChannel('takt-google');
    const done = (finish: () => void) => {
      clearTimeout(timer);
      channel.close();
      finish();
    };
    const timer = setTimeout(() => done(() => reject(new Error('Google didn’t answer.'))), WAIT);
    channel.onmessage = ({ data }: MessageEvent<string>) => {
      const answer = new URLSearchParams(data);
      if (answer.get('state') !== state) return;
      const accessToken = answer.get('access_token');
      const granted = (answer.get('scope') ?? '').split(' ');
      done(() => {
        if (!accessToken) reject(new Error('Google wasn’t connected.'));
        else if (!SCOPES.every((scope) => granted.includes(scope))) {
          reject(new Error('Takt needs both of the calendar permissions it asked for.'));
        } else {
          resolve({
            accessToken,
            expiresAt: Date.now() + Number(answer.get('expires_in') ?? 3600) * 1000,
          });
        }
      });
    };
  });
}
