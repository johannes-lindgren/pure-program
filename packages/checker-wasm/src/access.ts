/** Which files the checker may use. This is the only way from WebAssembly to the disk. */
import { realpathSync } from "node:fs";
import { posix } from "node:path";

/** Folders with everything inside, as full paths. What may be written may be read too. */
export interface Access {
  read: readonly string[];
  write: readonly string[];
}

const isWindows = process.platform === "win32";
/** On other systems, `A.ts` and `a.ts` are two files. */
export const IGNORES_CASE = isWindows || process.platform === "darwin";

/** A path with `/`, and without `.` and `..`, so that it can be compared. Windows takes `\` too, which could hide a `..`. */
export const normalized = (path: string): string => {
  const normal = posix.normalize(isWindows ? path.replaceAll("\\", "/") : path);
  return normal.length > 1 && normal.endsWith("/") ? normal.slice(0, -1) : normal;
};

const keyOf = (path: string): string => (IGNORES_CASE ? path.toLowerCase() : path);

/** The path itself, and all folders around it. */
const around = function* (path: string): Generator<string> {
  for (let current = path; ; ) {
    yield current;
    const parent = posix.dirname(current);
    if (parent === current || parent === ".") return;
    current = parent;
  }
};

/** Folders, and what is around them. */
class Folders {
  readonly #folders = new Set<string>();
  readonly #parents = new Set<string>();

  add(folder: string): void {
    const key = keyOf(normalized(folder));
    this.#folders.add(key);
    for (const parent of around(key)) this.#parents.add(parent);
  }

  /** Whether a normalized path is one of these or inside. */
  has(path: string): boolean {
    for (const parent of around(keyOf(path))) if (this.#folders.has(parent)) return true;
    return false;
  }

  /** Whether one of these is inside of a normalized path. */
  isAround(path: string): boolean {
    return this.#parents.has(keyOf(path));
  }
}

const SIZE = 1 << 24;
const USED = 0;
const LOCK = 1;
const HEADER = 8;

/** A list of texts that threads share. It only grows. */
export const createSharedList = (): SharedArrayBuffer => new SharedArrayBuffer(SIZE);

class SharedList {
  readonly #state: Int32Array;
  readonly #bytes: Buffer;
  #read = 0;

  constructor(memory: SharedArrayBuffer) {
    this.#state = new Int32Array(memory, 0, HEADER / 4);
    this.#bytes = Buffer.from(memory, HEADER);
  }

  /** What was added since the last time. */
  *news(): Generator<string> {
    const used = Atomics.load(this.#state, USED);
    while (this.#read < used) {
      const start = this.#read + 4;
      const end = start + this.#bytes.readUInt32LE(this.#read);
      this.#read = end;
      yield this.#bytes.toString("utf8", start, end);
    }
  }

  add(text: string): void {
    const bytes = Buffer.from(text);
    while (Atomics.compareExchange(this.#state, LOCK, 0, 1) !== 0) Atomics.wait(this.#state, LOCK, 1);
    try {
      const used = Atomics.load(this.#state, USED);
      const end = used + 4 + bytes.length;
      if (end > this.#bytes.length) throw new Error("The repository has too many links to other folders");
      this.#bytes.writeUInt32LE(bytes.length, used);
      bytes.copy(this.#bytes, used + 4);
      Atomics.store(this.#state, USED, end);
    } finally {
      Atomics.store(this.#state, LOCK, 0);
      Atomics.notify(this.#state, LOCK, 1);
    }
  }
}

/** What to add for the target of a link. A package finds those that it depends on next to it. */
const folderFor = (target: string): string => {
  const index = target.lastIndexOf("/node_modules/");
  return index === -1 ? target : target.slice(0, index + "/node_modules".length);
};

const realPath = (path: string): string | undefined => {
  try {
    return normalized(realpathSync.native(path));
  } catch {
    return undefined;
  }
};

/** Answers what one thread may do. */
export class Guard {
  readonly #readable = new Folders();
  readonly #writable = new Folders();
  /**
   * Where links in the readable folders lead, such as to the store of a package manager. The checker cannot make links, so all
   * of them were there before.
   */
  readonly #linked: SharedList;

  constructor({ read, write }: Access, linked: SharedArrayBuffer) {
    this.#linked = new SharedList(linked);
    for (const folder of [...read, ...write]) {
      this.#readable.add(folder);
      const real = realPath(folder);
      if (real !== undefined) this.#readable.add(real);
    }
    for (const folder of write) this.#writable.add(folder);
  }

  /** All paths here have to be normalized. */
  canRead(path: string): boolean {
    for (const folder of this.#linked.news()) this.#readable.add(folder);
    return this.#readable.has(path);
  }

  /** Whether it may know that this exists and what it is. That goes for the folders around the readable ones too. */
  canSee(path: string): boolean {
    return this.canRead(path) || this.#readable.isAround(path);
  }

  canWrite(path: string): boolean {
    return this.#writable.has(path);
  }

  /** The folders around those that it may write to may be missing. */
  canCreateFolder(path: string): boolean {
    return this.canWrite(path) || this.#writable.isAround(path);
  }

  /** Where links lead, which can be read from then on. */
  realPath(path: string): string | undefined {
    if (!this.canSee(path)) return undefined;
    const real = realPath(path);
    if (real !== undefined && this.canRead(path) && !this.canRead(real)) this.#linked.add(folderFor(real));
    return real;
  }
}
