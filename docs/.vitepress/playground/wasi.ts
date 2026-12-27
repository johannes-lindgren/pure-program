/**
 * Runs the checker in a browser, with files that are only in memory. It is the same program as in `packages/checker-wasm`, but
 * without threads: a page can only share memory between them if the server sends certain headers, and GitHub Pages does not.
 *
 * The functions are the part of WASI preview 1 that the checker uses.
 */

const OK = 0;
const EBADF = 8;
const EINVAL = 28;
const ENOENT = 44;
const NOT_POSSIBLE = 52;
const ENOTDIR = 54;

/** The root is the only folder that is open from the start. */
const ROOT = 3;
const ALL_RIGHTS = (1n << 29n) - 1n;
const IS_CHARACTERS = 2;
const IS_FOLDER = 3;
const IS_FILE = 4;

const encoder = new TextEncoder();
const decoder = new TextDecoder();

const decodeFile = (content: Uint8Array | undefined): string | undefined => content && decoder.decode(content);

const parentOf = (path: string): string => path.slice(0, path.lastIndexOf("/")) || "/";

/** Paths are full, with `/`. */
export class Files {
  readonly #files = new Map<string, Uint8Array<ArrayBuffer>>();
  /** The names in each folder. */
  readonly #folders = new Map<string, Set<string>>([["/", new Set()]]);

  addFolder(path: string): void {
    if (this.#folders.has(path)) return;
    this.#folders.set(path, new Set());
    this.#addName(path);
  }

  #addName(path: string): void {
    const parent = parentOf(path);
    this.addFolder(parent);
    this.#folders.get(parent)!.add(path.slice(path.lastIndexOf("/") + 1));
  }

  write(path: string, content: string | Uint8Array<ArrayBuffer>): void {
    this.#files.set(path, typeof content === "string" ? encoder.encode(content) : content);
    this.#addName(path);
  }

  read(path: string): Uint8Array<ArrayBuffer> | undefined {
    return this.#files.get(path);
  }

  remove(path: string): boolean {
    this.#folders.get(parentOf(path))?.delete(path.slice(path.lastIndexOf("/") + 1));
    return this.#files.delete(path);
  }

  names(folder: string): string[] {
    return [...(this.#folders.get(folder) ?? [])];
  }

  kindOf(path: string): typeof IS_FILE | typeof IS_FOLDER | undefined {
    return this.#files.has(path) ? IS_FILE : this.#folders.has(path) ? IS_FOLDER : undefined;
  }
}

class Exit {
  readonly code: number;

  constructor(code: number) {
    this.code = code;
  }
}

/** Collects what is printed. */
class Output {
  readonly #parts: Uint8Array<ArrayBuffer>[] = [];

  add(part: Uint8Array<ArrayBuffer>): void {
    this.#parts.push(part);
  }

  bytes(): Uint8Array<ArrayBuffer> {
    const all = new Uint8Array(this.#parts.reduce((sum, { length }) => sum + length, 0));
    let at = 0;
    for (const part of this.#parts) {
      all.set(part, at);
      at += part.length;
    }
    return all;
  }
}

export interface Result {
  code: number;
  output: Uint8Array<ArrayBuffer>;
  errors: string;
}

/** Asks TypeScript inside the checker something, through its API. */
type Ask = (method: string, payload: Uint8Array) => Uint8Array;
/** Starts a content mapper, which translates files to TypeScript. The result is the one of the protocol, with positions in bytes, and with its `diagnosticSource`. */
export type StartMapper = (folder: string, readFile: (path: string) => string | undefined, ask: Ask) => (name: string, content: string) => object;

type Open = { path: string; position: number };

/** Runs the program once, with a memory of its own. */
export const run = (module: WebAssembly.Module, files: Files, args: readonly string[], input: Uint8Array, startMapper?: StartMapper): Result => {
  const open = new Map<number, Open>([[ROOT, { path: "/", position: 0 }]]);
  const output = new Output();
  const errors = new Output();
  let lastOpen = ROOT;
  let inputPosition = 0;
  let answer: Uint8Array<ArrayBuffer> = new Uint8Array();
  let mapper: ReturnType<StartMapper> | undefined;
  let memory: WebAssembly.Memory;

  // The memory can have grown since the last call.
  const view = (): DataView => new DataView(memory.buffer);
  const bytesAt = (start: number, length: number): Uint8Array<ArrayBuffer> => new Uint8Array(memory.buffer as ArrayBuffer, start >>> 0, length >>> 0);
  const textAt = (start: number, length: number): string => decoder.decode(bytesAt(start, length));
  const setNumber = (target: number, value: number): void => view().setUint32(target >>> 0, value, true);

  const pathAt = (folder: number, start: number, length: number): string => {
    const parts: string[] = [];
    for (const part of `${open.get(folder)?.path ?? ""}/${textAt(start, length)}`.split("/")) {
      if (part === "..") parts.pop();
      else if (part !== "" && part !== ".") parts.push(part);
    }
    return `/${parts.join("/")}`;
  };

  const pieces = (list: number, count: number): Uint8Array<ArrayBuffer>[] => {
    const data = view();
    return Array.from({ length: count }, (_, index) => {
      const at = (list >>> 0) + index * 8;
      return bytesAt(data.getUint32(at, true), data.getUint32(at + 4, true));
    });
  };

  const writeStat = (target: number, path: string | undefined): number => {
    const kind = path === undefined ? IS_CHARACTERS : files.kindOf(path);
    if (kind === undefined) return ENOENT;
    bytesAt(target, 64).fill(0);
    const data = view();
    data.setUint8((target >>> 0) + 16, kind);
    data.setBigUint64((target >>> 0) + 32, BigInt((path !== undefined && files.read(path)?.length) || 0), true);
    return OK;
  };

  const terminated = args.map((arg) => encoder.encode(`${arg}\0`));

  const wasi = {
    args_sizes_get: (count: number, size: number): number => {
      setNumber(count, terminated.length);
      setNumber(size, terminated.reduce((sum, { length }) => sum + length, 0));
      return OK;
    },
    args_get: (pointers: number, target: number): number => {
      let at = target >>> 0;
      for (const [index, arg] of terminated.entries()) {
        setNumber((pointers >>> 0) + index * 4, at);
        bytesAt(at, arg.length).set(arg);
        at += arg.length;
      }
      return OK;
    },
    environ_sizes_get: (count: number, size: number): number => {
      setNumber(count, 0);
      setNumber(size, 0);
      return OK;
    },
    environ_get: (): number => OK,
    clock_time_get: (clock: number, _precision: bigint, target: number): number => {
      const now = clock === 0 ? Date.now() : performance.now();
      view().setBigUint64(target >>> 0, BigInt(Math.round(now * 1000)) * 1000n, true);
      return OK;
    },
    random_get: (target: number, length: number): number => {
      crypto.getRandomValues(bytesAt(target, length));
      return OK;
    },
    sched_yield: (): number => OK,
    proc_exit: (code: number): never => {
      throw new Exit(code);
    },

    fd_prestat_get: (number: number, target: number): number => {
      if (number !== ROOT) return EBADF;
      setNumber(target, 0);
      setNumber(target + 4, 1);
      return OK;
    },
    fd_prestat_dir_name: (number: number, target: number): number => {
      if (number !== ROOT) return EBADF;
      bytesAt(target, 1)[0] = 47;
      return OK;
    },
    fd_fdstat_get: (number: number, target: number): number => {
      const file = open.get(number);
      if (file === undefined && number > 2) return EBADF;
      bytesAt(target, 24).fill(0);
      const data = view();
      data.setUint8(target >>> 0, file === undefined ? IS_CHARACTERS : (files.kindOf(file.path) ?? 0));
      data.setBigUint64((target >>> 0) + 8, ALL_RIGHTS, true);
      data.setBigUint64((target >>> 0) + 16, ALL_RIGHTS, true);
      return OK;
    },
    fd_filestat_get: (number: number, target: number): number => {
      const file = open.get(number);
      return file === undefined && number > 2 ? EBADF : writeStat(target, file?.path);
    },
    fd_seek: (number: number, offset: bigint, from: number, target: number): number => {
      const file = open.get(number);
      if (file === undefined) return EBADF;
      const position = Number(offset) + [0, file.position, files.read(file.path)?.length ?? 0][from]!;
      if (!(position >= 0)) return EINVAL;
      file.position = position;
      view().setBigUint64(target >>> 0, BigInt(position), true);
      return OK;
    },
    fd_read: (number: number, list: number, count: number, target: number): number => {
      const file = open.get(number);
      const content = number === 0 ? input : file && files.read(file.path);
      if (content === undefined) return EBADF;
      let size = 0;
      for (const piece of pieces(list, count)) {
        const start = file?.position ?? inputPosition;
        const part = content.subarray(start, start + piece.length);
        piece.set(part);
        if (file === undefined) inputPosition += part.length;
        else file.position += part.length;
        size += part.length;
      }
      setNumber(target, size);
      return OK;
    },
    fd_write: (number: number, list: number, count: number, target: number): number => {
      const file = open.get(number);
      if (file === undefined && number !== 1 && number !== 2) return EBADF;
      let size = 0;
      for (const piece of pieces(list, count)) {
        size += piece.length;
        if (file === undefined) {
          (number === 1 ? output : errors).add(piece.slice());
          continue;
        }
        const before = files.read(file.path) ?? new Uint8Array();
        const after = new Uint8Array(Math.max(before.length, file.position + piece.length));
        after.set(before);
        after.set(piece, file.position);
        files.write(file.path, after);
        file.position += piece.length;
      }
      setNumber(target, size);
      return OK;
    },
    fd_close: (number: number): number => (open.delete(number) ? OK : EBADF),
    fd_readdir: (number: number, target: number, length: number, cookie: bigint, used: number): number => {
      const folder = open.get(number);
      if (folder === undefined) return EBADF;
      const names = files.names(folder.path);
      const buffer = bytesAt(target, length);
      let at = 0;
      for (let index = Number(cookie); index < names.length && at < buffer.length; index++) {
        const name = encoder.encode(names[index]);
        const entry = new Uint8Array(24 + name.length);
        const data = new DataView(entry.buffer);
        data.setBigUint64(0, BigInt(index + 1), true);
        data.setUint32(16, name.length, true);
        data.setUint8(20, files.kindOf(`${folder.path === "/" ? "" : folder.path}/${names[index]}`) ?? 0);
        entry.set(name, 24);
        // The last one may not fit. It is then asked for again.
        const part = entry.subarray(0, buffer.length - at);
        buffer.set(part, at);
        at += part.length;
      }
      setNumber(used, at);
      return OK;
    },

    path_filestat_get: (folder: number, _follows: number, start: number, length: number, target: number): number => writeStat(target, pathAt(folder, start, length)),
    path_open: (folder: number, _follows: number, start: number, length: number, how: number, _rights: bigint, _inherited: bigint, _flags: number, target: number): number => {
      const [creates, wantsFolder, , empties] = [1, 2, 4, 8].map((flag) => (how & flag) !== 0);
      const path = pathAt(folder, start, length);
      const kind = files.kindOf(path);
      if (kind === undefined && !creates) return ENOENT;
      if (wantsFolder && kind !== IS_FOLDER) return ENOTDIR;
      if (kind === undefined || (empties && kind === IS_FILE)) files.write(path, "");
      open.set(++lastOpen, { path, position: 0 });
      setNumber(target, lastOpen);
      return OK;
    },
    path_create_directory: (folder: number, start: number, length: number): number => {
      files.addFolder(pathAt(folder, start, length));
      return OK;
    },
    path_rename: (folder: number, start: number, length: number, newFolder: number, newStart: number, newLength: number): number => {
      const path = pathAt(folder, start, length);
      const content = files.read(path);
      if (content === undefined) return ENOENT;
      files.write(pathAt(newFolder, newStart, newLength), content);
      files.remove(path);
      return OK;
    },
    path_unlink_file: (folder: number, start: number, length: number): number => (files.remove(pathAt(folder, start, length)) ? OK : ENOENT),
    // The checker needs none of these.
    path_readlink: (): number => NOT_POSSIBLE,
    path_remove_directory: (): number => NOT_POSSIBLE,
    fd_filestat_set_times: (): number => NOT_POSSIBLE,
    poll_oneoff: (): number => NOT_POSSIBLE,
  };

  const answerWith = (bytes: Uint8Array<ArrayBuffer>): number => {
    answer = bytes;
    return bytes.length;
  };
  // The other side is in `crates/typescript/src/sandbox.rs`.
  const pure_program = {
    real_path: (start: number, length: number): number => {
      const path = pathAt(ROOT, start, length);
      return files.kindOf(path) === undefined ? -1 : answerWith(encoder.encode(path));
    },
    run_apart: (start: number, length: number): number => {
      try {
        return answerWith(run(module, files, ["pure-program", "--generate"], bytesAt(start, length).slice()).output);
      } catch {
        return -1;
      }
    },
    take_answer: (target: number): void => bytesAt(target, answer.length).set(answer),
    transform: (start: number, length: number): number => {
      const { fileName, content } = JSON.parse(textAt(start, length)) as { fileName: string; content: string };
      try {
        mapper ??= startMapper?.(parentOf(fileName), (path) => decodeFile(files.read(path)), askTypeScript);
        return mapper === undefined ? -1 : answerWith(encoder.encode(JSON.stringify(mapper(fileName, content))));
      } catch (error) {
        console.error(error);
        return -1;
      }
    },
    give_answer: (start: number, length: number): void => {
      given = bytesAt(start, length).slice();
    },
  };
  let given = new Uint8Array();
  /** The checker waits for `transform` meanwhile, and can answer. */
  const askTypeScript: Ask = (method, payload) => {
    const question = encoder.encode(`${method}\n`);
    answer = new Uint8Array(question.length + payload.length);
    answer.set(question);
    answer.set(payload, question.length);
    if (!(exports["ask_typescript"] as (length: number) => number)(answer.length)) throw new Error(`TypeScript cannot answer "${method}"`);
    return given;
  };

  const { exports } = new WebAssembly.Instance(module, { wasi_snapshot_preview1: wasi, pure_program });
  memory = exports["memory"] as WebAssembly.Memory;
  let code = 0;
  try {
    (exports["_start"] as () => void)();
  } catch (error) {
    if (!(error instanceof Exit)) throw error;
    code = error.code;
  }
  return { code, output: output.bytes(), errors: decoder.decode(errors.bytes()) };
};
