// The Rust core (web/engine), loaded as WebAssembly and called with JSON.

import { ConsoleStdout, OpenFile, File as MemoryFile, WASI } from '@bjorn3/browser_wasi_shim';
import { DATABASE_PATH, folder, type Files } from './files';
import { Refusal } from '../shared';

interface Exports {
  memory: WebAssembly.Memory;
  takt_alloc(length: number): number;
  takt_free(address: number, length: number): void;
  takt_call(address: number, length: number): bigint;
}

export interface EngineOptions {
  zone: string;
  deviceKind: string;
}

export class Engine {
  private exports!: Exports;

  private constructor(
    private readonly module: WebAssembly.Module,
    readonly files: Files,
    private options: EngineOptions,
  ) {}

  static async open(
    module: WebAssembly.Module,
    files: Files,
    options: EngineOptions,
  ): Promise<Engine> {
    const engine = new Engine(module, files, options);
    await engine.start();
    return engine;
  }

  /** A fresh instance over the same files: what it holds in memory is only
   * ever a cache of them. */
  async start(options: EngineOptions = this.options): Promise<void> {
    this.options = options;
    const wasi = new WASI(
      [],
      // The core asks the device's zone for the reads no one hands a clock.
      [`TZ=${options.zone}`],
      [
        new OpenFile(new MemoryFile([])),
        ConsoleStdout.lineBuffered((line) => console.log(line)),
        ConsoleStdout.lineBuffered((line) => console.warn(line)),
        folder(this.files),
      ],
    );
    const instance = await WebAssembly.instantiate(this.module, {
      wasi_snapshot_preview1: wasi.wasiImport,
    });
    wasi.initialize(instance as never);
    this.exports = instance.exports as unknown as Exports;
    this.call('open', {
      path: DATABASE_PATH,
      zone: options.zone,
      deviceKind: options.deviceKind,
    });
  }

  call<T = unknown>(method: string, args: unknown = null): T {
    const request = new TextEncoder().encode(JSON.stringify({ method, args }));
    const { takt_alloc, takt_free, takt_call } = this.exports;
    const address = takt_alloc(request.length);
    new Uint8Array(this.exports.memory.buffer, address, request.length).set(request);
    const packed = takt_call(address, request.length);
    takt_free(address, request.length);
    // `>>> 0`: an address past 2 GB would read as negative.
    const at = Number(packed >> 32n) >>> 0;
    const length = Number(packed & 0xffffffffn);
    const text = new TextDecoder().decode(new Uint8Array(this.exports.memory.buffer, at, length));
    takt_free(at, length);
    const answer = JSON.parse(text) as { ok: T } | { error: { code: string; message: string } };
    if ('error' in answer) throw new Refusal(answer.error.code, answer.error.message);
    return answer.ok;
  }
}
