// The two files the engine's SQLite keeps, in the browser's private storage.
//
// The WASI shim gives the engine a file system in memory and has a file backed
// by an OPFS handle. SQLite writes the database in place and its rollback
// journal beside it, and it is the journal that puts a half-written commit
// right when the tab is killed in the middle. So the journal has to outlive
// the tab as well: it is opened up front, and where SQLite would delete it,
// it is emptied, which means the same thing to SQLite ("nothing to undo").

import { Inode, PreopenDirectory, SyncOPFSFile, wasi } from '@bjorn3/browser_wasi_shim';

/** What the shim needs of a file: the OPFS handle, or a stand-in for one. */
export interface Handle {
  read(buffer: Uint8Array, options?: { at?: number }): number;
  write(buffer: Uint8Array, options?: { at?: number }): number;
  truncate(size: number): void;
  getSize(): number;
  flush(): void;
  close(): void;
}

export const FOLDER = '/data';
const DATABASE = 'takt.sqlite';
const JOURNAL = `${DATABASE}-journal`;
export const DATABASE_PATH = `${FOLDER}/${DATABASE}`;

/** A file that lasts as long as the tab: for a browser that won't store one. */
export class MemoryHandle implements Handle {
  private bytes = new Uint8Array(0);
  private size = 0;

  read(buffer: Uint8Array, options?: { at?: number }): number {
    const at = options?.at ?? 0;
    const part = this.bytes.subarray(at, Math.min(this.size, at + buffer.length));
    buffer.set(part);
    return part.length;
  }

  write(buffer: Uint8Array, options?: { at?: number }): number {
    const at = options?.at ?? 0;
    this.grow(at + buffer.length);
    this.bytes.set(buffer, at);
    this.size = Math.max(this.size, at + buffer.length);
    return buffer.length;
  }

  truncate(size: number): void {
    this.grow(size);
    if (size < this.size) this.bytes.fill(0, size, this.size);
    this.size = size;
  }

  getSize(): number {
    return this.size;
  }

  flush(): void {}
  close(): void {}

  private grow(size: number): void {
    if (size <= this.bytes.length) return;
    const next = new Uint8Array(Math.max(size, this.bytes.length * 2, 64 * 1024));
    next.set(this.bytes.subarray(0, this.size));
    this.bytes = next;
  }
}

/** TypeScript has this only in its worker library, which clashes with the DOM's. */
interface Syncable {
  createSyncAccessHandle(): Promise<Handle>;
}

export interface Files {
  database: Handle;
  journal: Handle;
  /** False when nothing survives closing the tab. */
  lasting: boolean;
}

export function memoryFiles(): Files {
  return { database: new MemoryHandle(), journal: new MemoryHandle(), lasting: false };
}

class Folder extends PreopenDirectory {
  constructor(private readonly files: Files) {
    super(
      FOLDER,
      new Map<string, Inode>([
        [DATABASE, new SyncOPFSFile(files.database as never)],
        [JOURNAL, new SyncOPFSFile(files.journal as never)],
      ]),
    );
  }

  override path_unlink_file(path: string): number {
    if (path !== JOURNAL) return super.path_unlink_file(path);
    this.files.journal.truncate(0);
    this.files.journal.flush();
    return wasi.ERRNO_SUCCESS;
  }
}

export function folder(files: Files): PreopenDirectory {
  return new Folder(files);
}

async function accountFolder(account: string): Promise<FileSystemDirectoryHandle> {
  const root = await navigator.storage.getDirectory();
  return root.getDirectoryHandle(`account-${account}`, { create: true });
}

/** The account's files, or ones in memory where the browser refuses to store
 * any (a private window in some browsers). */
export async function openFiles(account: string): Promise<Files> {
  const opened: Handle[] = [];
  try {
    const into = await accountFolder(account);
    for (const name of [DATABASE, JOURNAL]) {
      const file = await into.getFileHandle(name, { create: true });
      opened.push(await (file as unknown as Syncable).createSyncAccessHandle());
    }
    return { database: opened[0], journal: opened[1], lasting: true };
  } catch (error) {
    for (const handle of opened) handle.close();
    console.warn('takt: no lasting storage here', error);
    return memoryFiles();
  }
}

export function closeFiles(files: Files): void {
  files.database.close();
  files.journal.close();
}

export async function removeFiles(account: string): Promise<void> {
  try {
    const root = await navigator.storage.getDirectory();
    await root.removeEntry(`account-${account}`, { recursive: true });
  } catch (error) {
    if ((error as DOMException).name !== 'NotFoundError') throw error;
  }
}
