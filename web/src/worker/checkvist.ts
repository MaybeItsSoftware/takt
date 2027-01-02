// Lists out of Checkvist, as desktop/src/state/checkvist.rs brings them in.
// The key is used for the one visit and never kept.

import { Refusal } from '../shared';

interface Request {
  method: string;
  url: string;
  headers: Record<string, string>;
  body: string | null;
}

type Engine = <T>(method: string, args?: unknown) => T;

async function send(request: Request): Promise<string> {
  let answer: Response;
  try {
    answer = await fetch(request.url, {
      method: request.method,
      headers: request.headers,
      body: request.body ?? undefined,
      signal: AbortSignal.timeout(60_000),
      // The token is in the address, so it goes no further than Checkvist.
      referrerPolicy: 'no-referrer',
    });
  } catch {
    throw new Refusal('offline', 'Checkvist couldn’t be reached.');
  }
  if (answer.status === 401) {
    throw new Refusal('refused', 'Checkvist refused the email or API key.');
  }
  if (!answer.ok) throw new Refusal('refused', `Checkvist answered ${answer.status}.`);
  return answer.text();
}

export async function checkvistLists(engine: Engine, username: string, key: string) {
  const body = await send(engine('checkvist.request', { read: 'login', username, key }));
  const token = engine<string>('checkvist.token', { body });
  const lists = await send(engine('checkvist.request', { read: 'lists', token }));
  return { token, lists: engine<unknown[]>('checkvist.lists', { body: lists }) };
}

export async function importCheckvist(
  engine: Engine,
  list: { token: string; id: string; name: string },
) {
  const body = await send(
    engine('checkvist.request', { read: 'tasks', token: list.token, listId: list.id }),
  );
  return engine('checkvist.import', { id: list.id, name: list.name, body });
}
