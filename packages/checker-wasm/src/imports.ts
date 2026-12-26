/**
 * Everything that the WebAssembly module can call. It has no other way out: there is nothing here for the network, for starting
 * programs, or for links, and `Guard` decides about each path.
 *
 * Most of it is a part of WASI preview 1, as Rust uses it. `node:wasi` is not used, because it has no threads, and says that its
 * limits for files are not secure.
 */
import { randomFillSync } from "node:crypto";
import { closeSync, constants, fstatSync, lstatSync, mkdirSync, openSync, readdirSync, readSync, renameSync, statSync, unlinkSync, writeSync, type BigIntStats, type Dirent } from "node:fs";
import { posix } from "node:path";
import { isatty } from "node:tty";
import { normalized, type Guard } from "./access.js";

/** What only the first thread can do. */
export interface Host {
  startThread(argument: number): number;
  exit(code: number): never;
  /** Runs the checker with a memory of its own. Without an answer, it stopped too early. */
  runApart(input: Uint8Array): Uint8Array | undefined;
  print(target: 1 | 2, bytes: Uint8Array): void;
}

interface Options {
  memory: WebAssembly.Memory;
  args: readonly string[];
  env: readonly string[];
  input: Uint8Array;
  guard: Guard;
  /** Counts open files. All threads share it, so that the number of one thread never means another file in the next. */
  files: Int32Array;
  host: Host;
}

const OK = 0;
const ERRORS: Readonly<Record<string, number>> = { EACCES: 2, EBADF: 8, EBUSY: 10, EEXIST: 20, EINVAL: 28, EIO: 29, EISDIR: 31, ELOOP: 32, EMFILE: 33, ENAMETOOLONG: 37, ENFILE: 41, ENOENT: 44, ENOSPC: 51, ENOTDIR: 54, ENOTEMPTY: 55, EPERM: 63, EROFS: 69, EXDEV: 75 };
const NOT_POSSIBLE = 52;
const NOT_ALLOWED = 76;
const { EBADF = 0, EINVAL = 0, EIO = 0, ENOENT = 0, ENOTDIR = 0 } = ERRORS;

/** The root of the disk, which is the only folder that is open from the start. */
const ROOT = 3;
const ALL_RIGHTS = (1n << 29n) - 1n;
const RIGHT_TO_WRITE = 1n << 6n;
/** Without the rights to change and to ask for the position, WASI takes something for a terminal. */
const RIGHTS_OF_TERMINAL = ALL_RIGHTS & ~((1n << 2n) | (1n << 5n));
const CREATES = 1;
const IS_FOLDER = 2;
const IS_NEW = 4;
const EMPTIES = 8;

type Kind = 0 | 2 | 3 | 4 | 7;

const kindOf = (entry: Dirent | BigIntStats): Kind => (entry.isFile() ? 4 : entry.isDirectory() ? 3 : entry.isSymbolicLink() ? 7 : 0);

type Open = { path: string; entries?: Dirent[] } | { file: number; position: number };

export const createImports = ({ memory, args, env, input, guard, files, host }: Options): WebAssembly.Imports => {
  const open = new Map<number, Open>([[ROOT, { path: "/" }]]);
  let inputPosition = 0;
  let answer: Uint8Array = new Uint8Array();

  // The memory can have grown since the last call.
  const view = (): DataView => new DataView(memory.buffer);
  const bytesAt = (start: number, length: number): Buffer => Buffer.from(memory.buffer, start >>> 0, length >>> 0);
  const textAt = (start: number, length: number): string => bytesAt(start, length).toString("utf8");
  const setSize = (target: number, size: number): void => view().setUint32(target >>> 0, size, true);

  const pathAt = (folder: number, start: number, length: number): string => {
    const from = open.get(folder);
    if (from === undefined || !("path" in from)) throw Object.assign(new Error(), { code: "EBADF" });
    const path = normalized(posix.join(from.path, textAt(start, length)));
    // `C:/folder` is not inside of a root.
    return process.platform === "win32" ? path.replace(/^\/(?=[a-z]:)/i, "") : path;
  };

  /** Turns errors of the system into numbers. */
  const attempt = (work: () => number): number => {
    try {
      return work();
    } catch (error) {
      const { code } = error as NodeJS.ErrnoException;
      if (code === undefined) throw error;
      return ERRORS[code] ?? (code.startsWith("ERR_") ? EINVAL : EIO);
    }
  };

  const writeStat = (target: number, stat: BigIntStats): void => {
    const data = view();
    const start = target >>> 0;
    data.setBigUint64(start, BigInt.asUintN(64, stat.dev), true);
    data.setBigUint64(start + 8, BigInt.asUintN(64, stat.ino), true);
    data.setBigUint64(start + 16, BigInt(kindOf(stat)), true);
    data.setBigUint64(start + 24, stat.nlink, true);
    data.setBigUint64(start + 32, stat.size, true);
    data.setBigUint64(start + 40, stat.atimeNs, true);
    data.setBigUint64(start + 48, stat.mtimeNs, true);
    data.setBigUint64(start + 56, stat.ctimeNs, true);
  };

  /** The pieces of memory that a call reads or writes. */
  const pieces = (list: number, count: number): Buffer[] => {
    const data = view();
    return Array.from({ length: count }, (_, index) => {
      const at = (list >>> 0) + index * 8;
      return bytesAt(data.getUint32(at, true), data.getUint32(at + 4, true));
    });
  };

  const writeTexts = (texts: readonly string[], pointers: number, target: number): number => {
    let at = target >>> 0;
    for (const [index, text] of texts.entries()) {
      setSize((pointers >>> 0) + index * 4, at);
      at += bytesAt(at, Buffer.byteLength(text) + 1).write(`${text}\0`);
    }
    return OK;
  };
  const writeSizes = (texts: readonly string[], count: number, size: number): number => {
    setSize(count, texts.length);
    setSize(size, texts.reduce((sum, text) => sum + Buffer.byteLength(text) + 1, 0));
    return OK;
  };

  const add = (file: Open): number => {
    const number = Atomics.add(files, 0, 1) + ROOT + 1;
    open.set(number, file);
    return number;
  };

  const openPath = (path: string, how: number, writes: boolean, appends: boolean): Open | number => {
    if (writes ? !guard.canWrite(path) : !guard.canRead(path)) return writes ? NOT_ALLOWED : ENOENT;
    if (how & IS_FOLDER) return statSync(path).isDirectory() ? { path } : ENOTDIR;
    if (!writes) return { file: openSync(path, "r"), position: 0 };
    const flags = constants.O_RDWR | (how & CREATES && constants.O_CREAT) | (how & IS_NEW && constants.O_EXCL) | (how & EMPTIES && constants.O_TRUNC) | (appends ? constants.O_APPEND : 0);
    return { file: openSync(path, flags), position: 0 };
  };

  const wasi = {
    args_get: (pointers: number, target: number): number => writeTexts(args, pointers, target),
    args_sizes_get: (count: number, size: number): number => writeSizes(args, count, size),
    environ_get: (pointers: number, target: number): number => writeTexts(env, pointers, target),
    environ_sizes_get: (count: number, size: number): number => writeSizes(env, count, size),
    clock_time_get: (clock: number, _precision: bigint, target: number): number => {
      const now = clock === 0 ? BigInt(Date.now()) * 1_000_000n : process.hrtime.bigint();
      view().setBigUint64(target >>> 0, now, true);
      return OK;
    },
    random_get: (target: number, length: number): number => {
      bytesAt(target, length).set(randomFillSync(Buffer.alloc(length)));
      return OK;
    },
    sched_yield: (): number => OK,
    proc_exit: (code: number): never => host.exit(code),

    fd_prestat_get: (number: number, target: number): number => {
      if (number !== ROOT) return EBADF;
      view().setUint32(target >>> 0, 0, true);
      setSize(target + 4, 1);
      return OK;
    },
    fd_prestat_dir_name: (number: number, target: number): number => {
      if (number !== ROOT) return EBADF;
      bytesAt(target, 1).write("/");
      return OK;
    },
    fd_fdstat_get: (number: number, target: number): number => {
      const file = open.get(number);
      if (file === undefined && number > 2) return EBADF;
      const data = view();
      const start = target >>> 0;
      const kind: Kind = file === undefined ? 2 : "path" in file ? 3 : 4;
      data.setBigUint64(start, BigInt(kind), true);
      data.setBigUint64(start + 8, file === undefined && isatty(number) ? RIGHTS_OF_TERMINAL : ALL_RIGHTS, true);
      data.setBigUint64(start + 16, ALL_RIGHTS, true);
      return OK;
    },
    fd_filestat_get: (number: number, target: number): number =>
      attempt(() => {
        const file = open.get(number);
        if (file === undefined) return EBADF;
        writeStat(target, "path" in file ? statSync(file.path, { bigint: true }) : fstatSync(file.file, { bigint: true }));
        return OK;
      }),
    fd_seek: (number: number, offset: bigint, from: number, target: number): number =>
      attempt(() => {
        const file = open.get(number);
        if (file === undefined || "path" in file) return EBADF;
        const position = Number(offset) + [0, file.position, from === 2 ? fstatSync(file.file).size : 0][from]!;
        if (!(position >= 0)) return EINVAL;
        file.position = position;
        view().setBigUint64(target >>> 0, BigInt(position), true);
        return OK;
      }),
    fd_read: (number: number, list: number, count: number, target: number): number =>
      attempt(() => {
        const file = open.get(number);
        if (number !== 0 && (file === undefined || "path" in file)) return EBADF;
        let size = 0;
        for (const piece of pieces(list, count)) {
          let read: number;
          if (file === undefined || "path" in file) {
            const part = input.subarray(inputPosition, inputPosition + piece.length);
            piece.set(part);
            read = part.length;
            inputPosition += read;
          } else {
            read = readSync(file.file, piece, 0, piece.length, file.position);
            file.position += read;
          }
          size += read;
          if (read < piece.length) break;
        }
        setSize(target, size);
        return OK;
      }),
    fd_write: (number: number, list: number, count: number, target: number): number =>
      attempt(() => {
        const file = open.get(number);
        const parts = pieces(list, count);
        if (number === 1 || number === 2) {
          // One line should not end up inside of another one.
          host.print(number, Buffer.concat(parts));
        } else {
          if (file === undefined || "path" in file) return EBADF;
          for (const piece of parts) {
            for (let done = 0; done < piece.length; ) {
              const written = writeSync(file.file, piece, done, piece.length - done, file.position);
              done += written;
              file.position += written;
            }
          }
        }
        setSize(target, parts.reduce((sum, { length }) => sum + length, 0));
        return OK;
      }),
    fd_close: (number: number): number =>
      attempt(() => {
        const file = open.get(number);
        if (file === undefined) return EBADF;
        open.delete(number);
        if ("file" in file) closeSync(file.file);
        return OK;
      }),
    fd_readdir: (number: number, target: number, length: number, cookie: bigint, used: number): number =>
      attempt(() => {
        const folder = open.get(number);
        if (folder === undefined || !("path" in folder)) return EBADF;
        if (!guard.canRead(folder.path)) return ENOENT;
        if (cookie === 0n || folder.entries === undefined) folder.entries = readdirSync(folder.path, { withFileTypes: true });
        const buffer = bytesAt(target, length);
        let at = 0;
        for (let index = Number(cookie); index < folder.entries.length && at < buffer.length; index++) {
          const entry = folder.entries[index]!;
          const name = Buffer.from(entry.name);
          const bytes = Buffer.alloc(24 + name.length);
          bytes.writeBigUInt64LE(BigInt(index + 1), 0);
          bytes.writeUInt32LE(name.length, 16);
          bytes.writeUInt8(kindOf(entry), 20);
          name.copy(bytes, 24);
          // The last one may not fit. It is then asked for again.
          at += bytes.copy(buffer, at);
        }
        setSize(used, at);
        return OK;
      }),

    path_filestat_get: (folder: number, follows: number, start: number, length: number, target: number): number =>
      attempt(() => {
        const path = pathAt(folder, start, length);
        if (!guard.canSee(path)) return ENOENT;
        const stat = (follows & 1 ? statSync : lstatSync)(path, { bigint: true, throwIfNoEntry: false });
        if (stat === undefined) return ENOENT;
        writeStat(target, stat);
        return OK;
      }),
    path_open: (folder: number, _follows: number, start: number, length: number, how: number, rights: bigint, _inherited: bigint, flags: number, target: number): number =>
      attempt(() => {
        const writes = (rights & RIGHT_TO_WRITE) !== 0n || (how & (CREATES | EMPTIES)) !== 0;
        const file = openPath(pathAt(folder, start, length), how, writes, (flags & 1) !== 0);
        if (typeof file === "number") return file;
        setSize(target, add(file));
        return OK;
      }),
    path_create_directory: (folder: number, start: number, length: number): number =>
      attempt(() => {
        const path = pathAt(folder, start, length);
        if (!guard.canCreateFolder(path)) return NOT_ALLOWED;
        mkdirSync(path);
        return OK;
      }),
    path_rename: (folder: number, start: number, length: number, newFolder: number, newStart: number, newLength: number): number =>
      attempt(() => {
        const path = pathAt(folder, start, length);
        const newPath = pathAt(newFolder, newStart, newLength);
        if (!guard.canWrite(path) || !guard.canWrite(newPath)) return NOT_ALLOWED;
        renameSync(path, newPath);
        return OK;
      }),
    path_unlink_file: (folder: number, start: number, length: number): number =>
      attempt(() => {
        const path = pathAt(folder, start, length);
        if (!guard.canWrite(path)) return NOT_ALLOWED;
        unlinkSync(path);
        return OK;
      }),
    // The checker needs none of these.
    path_readlink: (): number => NOT_POSSIBLE,
    path_remove_directory: (): number => NOT_POSSIBLE,
    fd_filestat_set_times: (): number => NOT_POSSIBLE,
  };

  const answerWith = (bytes: Uint8Array | undefined): number => {
    if (bytes === undefined) return -1;
    answer = bytes;
    return bytes.length;
  };

  return {
    env: { memory },
    wasi_snapshot_preview1: wasi,
    wasi: { "thread-spawn": host.startThread },
    // The other side is in `crates/typescript/src/sandbox.rs`.
    pure_program: {
      real_path: (start: number, length: number): number => {
        const path = guard.realPath(normalized(textAt(start, length)));
        return answerWith(path === undefined ? undefined : Buffer.from(path));
      },
      run_apart: (start: number, length: number): number => answerWith(host.runApart(Uint8Array.from(bytesAt(start, length)))),
      take_answer: (target: number): void => bytesAt(target, answer.length).set(answer),
    },
  };
};
