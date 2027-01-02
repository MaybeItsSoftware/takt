// Signing in: email and password, or Google, with the accounts the apps use.

import { useEffect, useId, useState } from 'preact/hooks';
import { call } from '../client';
import { ownServer, server } from '../server';
import type { Status } from '../shared';
import { Ask } from './parts';
import { ServerPane } from './serverpane';

const PENDING = 'takt.signIn';

interface Pending {
  verifier: string;
  purpose: 'signIn' | 'recover';
}

const base64url = (bytes: Uint8Array) =>
  btoa(String.fromCharCode(...bytes))
    .replace(/\+/g, '-')
    .replace(/\//g, '_')
    .replace(/=+$/, '');

/** Starts a sign-in that leaves this page: only the browser that started it
 * can finish it, by showing the verifier behind the challenge (PKCE). */
async function begin(purpose: Pending['purpose']): Promise<string> {
  const verifier = base64url(crypto.getRandomValues(new Uint8Array(48)));
  const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(verifier));
  // Not sessionStorage: an emailed link opens in a tab of its own.
  localStorage.setItem(PENDING, JSON.stringify({ verifier, purpose } satisfies Pending));
  return base64url(new Uint8Array(digest));
}

/** Finishes what Google or an emailed link came back with, if this is that. */
export async function finishSignIn(): Promise<string | null> {
  const url = new URL(location.href);
  const code = url.searchParams.get('code');
  // GoTrue gives its errors in the fragment as well as the query.
  const fragment = new URLSearchParams(url.hash.slice(1));
  const problem =
    url.searchParams.get('error_description') ?? fragment.get('error_description');
  if (!code && !problem) return null;
  history.replaceState(null, '', '/today');
  if (problem) return problem.endsWith('.') ? problem : `${problem}.`;
  const kept = localStorage.getItem(PENDING);
  localStorage.removeItem(PENDING);
  if (!kept) {
    return 'That link was opened in a different browser from the one that asked for it. If it was to confirm your address, sign in with your password.';
  }
  const { verifier, purpose } = JSON.parse(kept) as Pending;
  try {
    await call('auth.exchange', { code, verifier, purpose });
    return null;
  } catch (error) {
    return (error as Error).message;
  }
}

type Form = 'signIn' | 'signUp' | 'recover';

const TITLES: Record<Form, string> = {
  signIn: 'Sign in',
  signUp: 'Create an account',
  recover: 'Reset your password',
};

export function SignIn(props: { status: Status; problem: string | null }) {
  const { status } = props;
  const [form, setForm] = useState<Form>('signIn');
  const [email, setEmail] = useState(status.email ?? '');
  const [password, setPassword] = useState('');
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState(props.problem);
  const [sent, setSent] = useState<string | null>(null);
  const [serving, setServing] = useState(false);
  const [forgetting, setForgetting] = useState(false);
  const [emailId, passwordId] = [useId(), useId()];
  useEffect(() => setProblem(props.problem), [props.problem]);
  useEffect(() => {
    if (status.email) setEmail((typed) => typed || status.email!);
  }, [status.email]);

  const show = (next: Form) => {
    setForm(next);
    setProblem(null);
    setSent(null);
  };
  const submit = async () => {
    setBusy(true);
    setProblem(null);
    try {
      const redirect = `${location.origin}/`;
      const address = email.trim();
      if (form === 'signIn') {
        await call('auth.signIn', { email: address, password });
      } else if (form === 'signUp') {
        const challenge = await begin('signIn');
        const signedIn = await call<boolean>('auth.signUp', {
          email: address,
          password,
          redirect,
          challenge,
        });
        if (!signedIn) setSent(`Check ${address} for a link to confirm the address.`);
      } else {
        const challenge = await begin('recover');
        await call('auth.recover', { email: address, redirect, challenge });
        setSent(
          `If ${address} has an account, a link to set a new password is on its way. Open it in this browser.`,
        );
      }
    } catch (error) {
      setProblem((error as Error).message);
    } finally {
      setBusy(false);
    }
  };
  const away = async (provider: 'google' | 'apple') => {
    setBusy(true);
    const challenge = await begin('signIn');
    const query = new URLSearchParams({
      provider,
      redirect_to: `${location.origin}/`,
      code_challenge: challenge,
      code_challenge_method: 's256',
    });
    location.assign(`${server().auth}/auth/v1/authorize?${query}`);
  };

  return (
    <main class="sign-in">
      <form
        onSubmit={(event) => {
          event.preventDefault();
          void submit();
        }}
      >
        <h1>{TITLES[form]}</h1>
        {status.phase === 'sessionEnded' ? (
          <p>You’ve been signed out. Sign in again to carry on; your tasks here are kept.</p>
        ) : null}
        {form === 'recover' ? null : (
          <>
            <button
              type="button"
              class="button google"
              disabled={busy}
              onClick={() => void away('apple')}
            >
              <AppleMark />
              Continue with Apple
            </button>
            <button
              type="button"
              class="button google"
              disabled={busy}
              onClick={() => void away('google')}
            >
              <GoogleMark />
              Continue with Google
            </button>
            <p class="or">or with your email address</p>
          </>
        )}
        <label for={emailId}>Email address</label>
        <input
          id={emailId}
          class="field"
          type="email"
          autocomplete="email"
          required
          value={email}
          onInput={(event) => setEmail(event.currentTarget.value)}
        />
        {form === 'recover' ? null : (
          <>
            <label for={passwordId}>Password</label>
            <input
              id={passwordId}
              class="field"
              type="password"
              autocomplete={form === 'signUp' ? 'new-password' : 'current-password'}
              required
              value={password}
              onInput={(event) => setPassword(event.currentTarget.value)}
            />
          </>
        )}
        {problem ? (
          <p class="problem" role="alert">
            {problem}
          </p>
        ) : null}
        {sent ? <p role="status">{sent}</p> : null}
        <button type="submit" class="button primary" disabled={busy}>
          {form === 'recover' ? 'Send the link' : TITLES[form]}
        </button>
        <div class="other-forms">
          {form === 'signIn' ? (
            <>
              <button type="button" class="button" onClick={() => show('signUp')}>
                Create an account
              </button>
              <button type="button" class="button" onClick={() => show('recover')}>
                Forgotten password
              </button>
            </>
          ) : (
            <button type="button" class="button" onClick={() => show('signIn')}>
              Back to signing in
            </button>
          )}
          {form === 'signIn' && status.phase !== 'sessionEnded' ? (
            <button type="button" class="button" onClick={() => setServing(true)}>
              {ownServer() ? `Syncing with ${new URL(server().sync).host}` : 'Use your own server'}
            </button>
          ) : null}
          {status.phase === 'sessionEnded' ? (
            <button type="button" class="button" onClick={() => setForgetting(true)}>
              Remove my tasks from this browser
            </button>
          ) : null}
        </div>
      </form>
      {serving ? <ServerPane onClose={() => setServing(false)} /> : null}
      {forgetting ? (
        <Ask
          title="Remove your tasks from this browser?"
          text="Anything changed here since it last synced is deleted. What has reached your account stays there."
          confirm="Remove"
          onConfirm={() => void call('auth.signOut', { losing: true })}
          onClose={() => setForgetting(false)}
        />
      ) : null}
    </main>
  );
}

export function NewPassword() {
  const [password, setPassword] = useState('');
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const id = useId();
  return (
    <main class="sign-in">
      <form
        onSubmit={async (event) => {
          event.preventDefault();
          setBusy(true);
          setProblem(null);
          try {
            await call('auth.setPassword', { password });
          } catch (error) {
            setProblem((error as Error).message);
          } finally {
            setBusy(false);
          }
        }}
      >
        <h1>Choose a new password</h1>
        <label for={id}>New password</label>
        <input
          id={id}
          class="field"
          type="password"
          autocomplete="new-password"
          required
          value={password}
          onInput={(event) => setPassword(event.currentTarget.value)}
        />
        {problem ? (
          <p class="problem" role="alert">
            {problem}
          </p>
        ) : null}
        <button type="submit" class="button primary" disabled={busy}>
          Save password
        </button>
      </form>
    </main>
  );
}

/** Apple's mark, as its sign-in branding asks for it. */
function AppleMark() {
  return (
    <svg width="18" height="18" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
      <path d="M17.05 12.54c-.03-2.85 2.33-4.22 2.43-4.28-1.32-1.94-3.39-2.2-4.12-2.23-1.75-.18-3.42 1.03-4.31 1.03-.89 0-2.26-1.01-3.71-.98-1.91.03-3.67 1.11-4.65 2.82-1.98 3.44-.51 8.54 1.42 11.33.95 1.37 2.07 2.9 3.55 2.85 1.43-.06 1.97-.92 3.69-.92 1.72 0 2.21.92 3.72.89 1.53-.03 2.5-1.39 3.44-2.77 1.08-1.59 1.53-3.13 1.55-3.21-.03-.01-2.98-1.14-3.01-4.53zM14.22 4.16c.78-.95 1.31-2.27 1.17-3.58-1.13.05-2.49.75-3.3 1.7-.73.84-1.36 2.18-1.19 3.47 1.26.1 2.54-.64 3.32-1.59z" />
    </svg>
  );
}

/** Google's mark, as its sign-in branding asks for it. */
function GoogleMark() {
  return (
    <svg width="18" height="18" viewBox="0 0 48 48" aria-hidden="true">
      <path
        fill="#EA4335"
        d="M24 9.5c3.54 0 6.71 1.22 9.21 3.6l6.85-6.85C35.9 2.38 30.47 0 24 0 14.62 0 6.51 5.38 2.56 13.22l7.98 6.19C12.43 13.72 17.74 9.5 24 9.5z"
      />
      <path
        fill="#4285F4"
        d="M46.98 24.55c0-1.57-.15-3.09-.38-4.55H24v9.02h12.94c-.58 2.96-2.26 5.48-4.78 7.18l7.73 6c4.51-4.18 7.09-10.36 7.09-17.65z"
      />
      <path
        fill="#FBBC05"
        d="M10.53 28.59c-.48-1.45-.76-2.99-.76-4.59s.27-3.14.76-4.59l-7.98-6.19C.92 16.46 0 20.12 0 24c0 3.88.92 7.54 2.56 10.78l7.97-6.19z"
      />
      <path
        fill="#34A853"
        d="M24 48c6.48 0 11.93-2.13 15.89-5.81l-7.73-6c-2.15 1.45-4.92 2.3-8.16 2.3-6.26 0-11.57-4.22-13.47-9.91l-7.98 6.19C6.51 42.62 14.62 48 24 48z"
      />
    </svg>
  );
}
