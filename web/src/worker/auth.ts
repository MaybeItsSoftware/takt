// Signing in, against the auth server (GoTrue) the apps use. The requests are
// those of desktop/src/sync/auth.rs, less its `apikey` header, which GoTrue
// ignores and a browser would have to ask leave to send.

import { Refusal } from '../shared';

export interface Session {
  accessToken: string;
  refreshToken: string;
  /** Seconds since the epoch. */
  expiresAt: number;
  userId: string;
  email: string | null;
}

/** The auth server couldn't be asked. Nothing is known about the session. */
export class Unreachable extends Error {}

export class Auth {
  constructor(
    private readonly base: string,
    /** Only for a server of the person's own on hosted Supabase. */
    private readonly key?: string,
  ) {}

  private async send(
    method: string,
    path: string,
    body: unknown,
    token?: string,
  ): Promise<Record<string, unknown>> {
    let response: Response;
    try {
      response = await fetch(`${this.base}/auth/v1/${path}`, {
        method,
        headers: {
          'Content-Type': 'application/json',
          ...(this.key ? { apikey: this.key } : {}),
          ...(token ? { Authorization: `Bearer ${token}` } : {}),
        },
        body: JSON.stringify(body),
        signal: AbortSignal.timeout(30_000),
      });
    } catch {
      throw new Unreachable('Sign-in couldn’t be reached. Check your connection.');
    }
    const answer = (await response.json().catch(() => ({}))) as Record<string, unknown>;
    if (response.ok) return answer;
    const said = ['error_description', 'msg', 'message', 'error']
      .map((key) => answer[key])
      .find((value): value is string => typeof value === 'string');
    const message = said ? sentence(said) : `Sign-in answered ${response.status}.`;
    // Being told to slow down says nothing about the session either.
    if (response.status >= 500 || response.status === 429 || response.status === 408) {
      throw new Unreachable(message);
    }
    throw new Refusal(String(answer.error_code ?? 'refused'), message);
  }

  async signIn(email: string, password: string): Promise<Session> {
    return session(await this.send('POST', 'token?grant_type=password', { email, password }));
  }

  /** Nothing when the address has to be confirmed first. */
  async signUp(
    email: string,
    password: string,
    redirect: string,
    challenge: string,
  ): Promise<Session | null> {
    const answer = await this.send('POST', `signup?redirect_to=${encodeURIComponent(redirect)}`, {
      email,
      password,
      code_challenge: challenge,
      code_challenge_method: 's256',
    });
    return answer.access_token ? session(answer) : null;
  }

  async recover(email: string, redirect: string, challenge: string): Promise<void> {
    await this.send('POST', `recover?redirect_to=${encodeURIComponent(redirect)}`, {
      email,
      code_challenge: challenge,
      code_challenge_method: 's256',
    });
  }

  /** A code brought back by Google or an emailed link, for a session. */
  async exchange(code: string, verifier: string): Promise<Session> {
    return session(
      await this.send('POST', 'token?grant_type=pkce', {
        auth_code: code,
        code_verifier: verifier,
      }),
    );
  }

  async refresh(refreshToken: string): Promise<Session> {
    return session(
      await this.send('POST', 'token?grant_type=refresh_token', { refresh_token: refreshToken }),
    );
  }

  async setPassword(token: string, password: string): Promise<void> {
    await this.send('PUT', 'user', { password }, token);
  }

  /** Ends this browser's session and no other device's. */
  async signOut(token: string): Promise<void> {
    await this.send('POST', 'logout?scope=local', {}, token).catch(() => undefined);
  }
}

function session(answer: Record<string, unknown>): Session {
  const user = (answer.user ?? {}) as Record<string, unknown>;
  if (
    typeof answer.access_token !== 'string' ||
    typeof answer.refresh_token !== 'string' ||
    typeof user.id !== 'string'
  ) {
    throw new Unreachable('Sign-in gave back no session.');
  }
  const now = Math.floor(Date.now() / 1000);
  return {
    accessToken: answer.access_token,
    refreshToken: answer.refresh_token,
    expiresAt: Number(answer.expires_at ?? now + Number(answer.expires_in ?? 3600)),
    userId: user.id,
    email: typeof user.email === 'string' ? user.email : null,
  };
}

/** GoTrue's messages start anyhow and end without a full stop. */
export function sentence(text: string): string {
  const trimmed = text.trim();
  const out = trimmed.charAt(0).toUpperCase() + trimmed.slice(1);
  return /[.!?]$/.test(out) ? out : `${out}.`;
}
