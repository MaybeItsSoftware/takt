// Sharing a list, as desktop/src/sync/sharing.rs does it: the core makes and
// reads the bodies, and this carries them. The shared rows themselves come
// and go in the ordinary cycle, which the Keeper runs around each of these.

export interface Carrier {
  server: string;
  engine<T>(method: string, args?: unknown): T;
  request(method: string, path: string, body?: string): Promise<string>;
}

interface Recorded {
  name: string;
  listId: string;
  invitesPath: string;
}

export async function share(
  { server, engine, request }: Carrier,
  method: string,
  args: Record<string, string>,
): Promise<unknown> {
  switch (method) {
    // Shares the list if it isn't yet, then makes an invite: one each, since
    // an invite is used once.
    case 'share.invite': {
      const plan = engine<{ path: string; body: string; invitesPath: string | null }>(
        'space.share',
        { id: args.id },
      );
      let path = plan.invitesPath;
      if (!path) {
        const body = await request('POST', plan.path, plan.body);
        path = engine<Recorded>('space.record', { body }).invitesPath;
      }
      const body = await request('POST', path, '{}');
      return engine('space.invite', { body, server });
    }
    case 'share.join': {
      const plan = engine<{ path: string; acceptPath: string }>('space.code', { text: args.text });
      const preview = engine<{ owner: string | null; joined: boolean }>('space.preview', {
        body: await request('GET', plan.path),
      });
      const body = await request('POST', plan.acceptPath, '{}');
      const { name, listId } = engine<Recorded>('space.record', { body });
      return { ...preview, name, listId };
    }
    case 'share.leave':
    case 'share.stop': {
      const stopped = method === 'share.stop';
      const plan = engine<{ path: string; spaceId: string }>(
        stopped ? 'space.stop' : 'space.leave',
        { id: args.id },
      );
      await request('DELETE', plan.path);
      engine('space.forget', { spaceId: plan.spaceId, stopped });
      return null;
    }
    case 'share.remove': {
      const { path } = engine<{ path: string }>('space.member', args);
      await request('DELETE', path);
      return null;
    }
    default:
      throw new Error(`no such call: ${method}`);
  }
}
