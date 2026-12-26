/** What WebAssembly can do with its imports, whatever code is in the module. */
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { afterAll, beforeEach, expect, test } from "vitest";
import { createSharedList, Guard } from "../src/access.js";
import { createImports } from "../src/imports.js";

const OK = 0;
const NO_FILE = 44;
const NOT_ALLOWED = 76;
const ROOT = 3;
const READ = 1n << 1n;
const WRITE = 1n << 6n;
const CREATES = 1;
const IS_FOLDER = 2;

const slashed = (path: string): string => path.replaceAll("\\", "/");
const top = slashed(realpathSync.native(mkdtempSync(join(tmpdir(), "sandbox-"))));
afterAll(() => rmSync(top, { recursive: true }));

let count = 0;
let folder: string;

const add = (path: string, text = path): void => {
  mkdirSync(dirname(join(folder, path)), { recursive: true });
  writeFileSync(join(folder, path), text);
};
const link = (path: string, target: string): void => {
  mkdirSync(dirname(join(folder, path)), { recursive: true });
  // On Windows, everyone may create a junction, but not a link.
  symlinkSync(join(folder, target), join(folder, path), "junction");
};

beforeEach(() => {
  folder = `${top}/${count++}`;
  add("secret.txt");
  add("repo/src/a.ts");
  add("repo/cache/old.json");
});

type Call = (...args: (number | bigint)[]) => number;

/** The functions that WebAssembly gets, called with texts. */
const sandbox = (linked = createSharedList()) => {
  const memory = new WebAssembly.Memory({ initial: 2, maximum: 2, shared: true });
  const imports = createImports({
    memory,
    args: [],
    env: [],
    input: new Uint8Array(),
    guard: new Guard({ read: [`${folder}/repo`], write: [`${folder}/repo/cache`] }, linked),
    files: new Int32Array(new SharedArrayBuffer(4)),
    host: { startThread: () => 0, exit: () => { throw new Error("exit"); }, runApart: () => undefined, print: () => undefined },
  });
  const wasi = imports["wasi_snapshot_preview1"] as unknown as Record<string, Call>;
  const own = imports["pure_program"] as unknown as Record<string, Call>;
  const bytes = Buffer.from(memory.buffer);
  const put = (text: string, at: number): [number, number] => [at, bytes.write(text, at)];
  const full = (path: string): string => (path.startsWith("/") || /^[a-z]:/i.test(path) ? path : `${folder}/${path}`);

  const open = (path: string, rights = READ, how = 0): { error: number; file: number } => {
    const error = wasi["path_open"]!(ROOT, 1, ...put(full(path), 1024), how, rights, 0n, 0, 16);
    return { error, file: bytes.readUInt32LE(16) };
  };
  /** The memory from 4096 on, after a call that fills it. */
  const filled = (fill: (pieces: number, size: number) => number): string => {
    bytes.writeUInt32LE(4096, 32);
    bytes.writeUInt32LE(8192, 36);
    expect(fill(32, 40)).toBe(OK);
    return bytes.toString("utf8", 4096, 4096 + bytes.readUInt32LE(40));
  };
  return {
    imports,
    open: (path: string, rights?: bigint, how?: number) => open(path, rights, how).error,
    read: (path: string): string | number => {
      const { error, file } = open(path);
      return error || filled((pieces, size) => wasi["fd_read"]!(file, pieces, 1, size));
    },
    write: (path: string, text: string): number => {
      const { error, file } = open(path, WRITE, CREATES);
      if (error) return error;
      bytes.writeUInt32LE(4096, 32);
      bytes.writeUInt32LE(put(text, 4096)[1], 36);
      return wasi["fd_write"]!(file, 32, 1, 40) || wasi["fd_close"]!(file);
    },
    /** What is in a folder, as names and kinds. */
    list: (path: string): [string, number][] | number => {
      const { error, file } = open(path, READ, IS_FOLDER);
      if (error) return error;
      const found = Buffer.from(filled((_, size) => wasi["fd_readdir"]!(file, 4096, 8192, 0n, size)));
      const entries: [string, number][] = [];
      for (let at = 0; at < found.length; ) {
        const length = found.readUInt32LE(at + 16);
        entries.push([found.toString("utf8", at + 24, at + 24 + length), found.readUInt8(at + 20)]);
        at += 24 + length;
      }
      return entries.sort();
    },
    stat: (path: string): number => wasi["path_filestat_get"]!(ROOT, 1, ...put(full(path), 1024), 4096),
    createFolder: (path: string): number => wasi["path_create_directory"]!(ROOT, ...put(full(path), 1024)),
    remove: (path: string): number => wasi["path_unlink_file"]!(ROOT, ...put(full(path), 1024)),
    rename: (path: string, to: string): number => wasi["path_rename"]!(ROOT, ...put(full(path), 1024), ROOT, ...put(full(to), 2048)),
    realPath: (path: string): string | undefined => {
      const length = own["real_path"]!(...put(full(path), 1024));
      if (length < 0) return undefined;
      own["take_answer"]!(4096);
      return bytes.toString("utf8", 4096, 4096 + length);
    },
  };
};

test("has these functions and no others", () => {
  const { imports } = sandbox();
  const names = Object.fromEntries(Object.entries(imports).map(([name, functions]) => [name, Object.keys(functions).sort()]));
  expect(names).toEqual({
    env: ["memory"],
    wasi: ["thread-spawn"],
    pure_program: ["real_path", "run_apart", "take_answer"],
    wasi_snapshot_preview1: [
      "args_get", "args_sizes_get", "clock_time_get", "environ_get", "environ_sizes_get", "fd_close", "fd_fdstat_get", "fd_filestat_get", "fd_filestat_set_times",
      "fd_prestat_dir_name", "fd_prestat_get", "fd_read", "fd_readdir", "fd_seek", "fd_write", "path_create_directory", "path_filestat_get", "path_open", "path_readlink",
      "path_remove_directory", "path_rename", "path_unlink_file", "proc_exit", "random_get", "sched_yield",
    ],
  });
});

test("reads the repository", () => {
  const { list, read, stat } = sandbox();
  expect(read("repo/src/a.ts")).toBe("repo/src/a.ts");
  expect(read("repo/src/../src/./a.ts")).toBe("repo/src/a.ts");
  expect(list("repo")).toEqual([["cache", 3], ["src", 3]]);
  expect(stat("repo/src/a.ts")).toBe(OK);
  expect(stat("repo/src/b.ts")).toBe(NO_FILE);
});

test("finds nothing outside of it", () => {
  add("repository/b.ts");
  const { list, read, realPath, stat } = sandbox();
  for (const path of ["secret.txt", "repo/../secret.txt", "repo/src/../../secret.txt", "repo//..//secret.txt", "repository/b.ts", "/etc/hostname", "/../etc/hostname"]) {
    expect([path, read(path), stat(path), realPath(path)]).toEqual([path, NO_FILE, NO_FILE, undefined]);
  }
  // Another way to write it on Windows. Elsewhere, it is a strange name.
  expect(read("repo\\..\\secret.txt")).toBe(NO_FILE);
  // The folders around it can be seen, but not what is in them.
  expect(stat(".")).toBe(OK);
  expect(list(".")).toBe(NO_FILE);
});

test("writes only where it may", () => {
  const { createFolder, open, remove, rename, write } = sandbox();
  expect(write("repo/cache/new.json", "{}")).toBe(OK);
  expect(rename("repo/cache/new.json", "repo/cache/newer.json")).toBe(OK);
  expect(readFileSync(`${folder}/repo/cache/newer.json`, "utf8")).toBe("{}");
  expect(createFolder("repo/cache/inside")).toBe(OK);
  expect(remove("repo/cache/old.json")).toBe(OK);

  for (const path of ["repo/src/a.ts", "repo/src/new.ts", "repo/cache/../src/a.ts", "secret.txt"]) {
    expect([path, write(path, "changed"), remove(path), rename(path, "repo/cache/taken"), rename("repo/cache/newer.json", path)]).toEqual([path, ...Array(4).fill(NOT_ALLOWED)]);
  }
  // Emptying a file is writing too, whatever else is asked for.
  expect(open("repo/src/a.ts", READ, 8)).toBe(NOT_ALLOWED);
  expect(createFolder("repo/other")).toBe(NOT_ALLOWED);
  expect(readFileSync(`${folder}/repo/src/a.ts`, "utf8")).toBe("repo/src/a.ts");
  expect(readFileSync(`${folder}/secret.txt`, "utf8")).toBe("secret.txt");
  expect(existsSync(`${folder}/repo/src/new.ts`)).toBe(false);
});

test("creates the folders around the one that it writes to", () => {
  rmSync(`${folder}/repo`, { recursive: true });
  const { createFolder } = sandbox();
  expect([createFolder("repo"), createFolder("repo/cache")]).toEqual([OK, OK]);
});

test("follows links that are in the repository, and finds what is next to a package", () => {
  add("store/one/node_modules/one/index.js");
  add("store/one/node_modules/two/index.js");
  add("store/three/node_modules/three/index.js");
  link("repo/node_modules/one", "store/one/node_modules/one");
  const linked = createSharedList();
  const { read, realPath } = sandbox(linked);
  const other = sandbox(linked);
  expect(read("store/one/node_modules/one/index.js")).toBe(NO_FILE);
  expect(realPath("repo/node_modules/one/index.js")).toBe(`${folder}/store/one/node_modules/one/index.js`);
  // Other threads know it too.
  for (const { read } of [sandbox(linked), other]) {
    expect(read("store/one/node_modules/one/index.js")).toBe("store/one/node_modules/one/index.js");
    expect(read("store/one/node_modules/two/index.js")).toBe("store/one/node_modules/two/index.js");
    expect(read("store/three/node_modules/three/index.js")).toBe(NO_FILE);
  }
});
