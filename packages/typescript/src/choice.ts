import type ts from "typescript";

let choice: typeof ts | undefined;
let isTaken = false;

/** Sets the TypeScript that `@pure-program/typescript` gives. This has to happen before anything imports that. */
export const choose = (typescript: typeof ts): void => {
  if (isTaken) throw new Error("Import `@pure-program/typescript/seven` before everything else, because TypeScript 6 is in use already");
  choice = typescript;
};

export const chosen = (): typeof ts | undefined => {
  isTaken = true;
  return choice;
};
