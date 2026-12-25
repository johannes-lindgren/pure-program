/** The running TypeScript 7, and what it has to be told about files. */
import type ts from "typescript";
import { serverFS } from "typescript7/fs";
import { API } from "typescript7/sync";
import { system } from "./system.js";

let main: API | undefined;

/** Programs share it, so that they also share the files that were read. */
export const session = (): API => (main ??= new API({ cwd: system.getCurrentDirectory() }));

type FileHost = Pick<ts.ModuleResolutionHost, "fileExists" | "readFile">;
const others = new Map<FileHost["fileExists"], API>();

/**
 * One that sees the files as a host does. Asking the host takes time, and each
 * is a process of its own, so there should be few of them.
 */
export const sessionFor = (host: FileHost): API => {
  if (host.fileExists === system.fileExists) return session();
  let found = others.get(host.fileExists);
  if (!found) {
    found = new API({
      cwd: system.getCurrentDirectory(),
      fs: {
        fileExists: (name) => host.fileExists(name),
        readFile: (name) => host.readFile(name),
        directoryExists: serverFS.useOS,
        getAccessibleEntries: serverFS.useOS,
        realpath: serverFS.useOS,
        stat: serverFS.useOS,
        writeFile: serverFS.noop,
        removeFile: serverFS.noop,
      },
    });
    others.set(host.fileExists, found);
  }
  return found;
};

const cleanUps: (() => void)[] = [];

/** For what is only useful as long as the processes run. */
export const onClose = (run: () => void): void => void cleanUps.push(run);

/** Ends all processes. They would also end with this one. */
export const closeAll = (): void => {
  for (const each of [main, ...others.values()]) each?.close();
  main = undefined;
  others.clear();
  for (const run of cleanUps) run();
};
