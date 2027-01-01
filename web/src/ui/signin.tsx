// Signing in: email and password, or Google, with the accounts the apps use.

import { useEffect, useId, useState } from 'preact/hooks';
import { call } from '../client';
import type { Status } from '../shared';
import { Ask } from './parts';

const AUTH_URL = (import.meta.env.VITE_AUTH_URL as string).replace(/\/+$/, '');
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
  const google = async () => {
    setBusy(true);
    const challenge = await begin('signIn');
    const query = new URLSearchParams({
      provider: 'google',
      redirect_to: `${location.origin}/`,
      code_challenge: challenge,
      code_challenge_method: 's256',
    });
    location.assign(`${AUTH_URL}/auth/v1/authorize?${query}`);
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
            <button type="button" class="button google" disabled={busy} onClick={google}>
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
          {status.phase === 'sessionEnded' ? (
            <button type="button" class="button" onClick={() => setForgetting(true)}>
              Remove my tasks from this browser
            </button>
          ) : null}
        </div>
      </form>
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
