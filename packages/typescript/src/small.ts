/**
 * Makes `@pure-program/typescript` give the few parts of TypeScript 7 that
 * reading a config takes. Loading all of it takes longer than that itself, so
 * the rest only loads if something asks for it, such as a `.d.pts` file.
 */
import { createRequire } from "node:module";
import type ts from "typescript";
import { choose } from "./choice.js";
import { findConfigFile, system } from "./seven/system.js";

type Seven = typeof import("./seven/index.js") & typeof import("./seven/session.js");
type TranspileModule = (text: string, options: ts.TranspileOptions) => Pick<ts.TranspileOutput, "outputText">;

let isLoaded = false;
const load = (file: "index" | "session"): Seven => {
  isLoaded = true;
  return createRequire(import.meta.url)(`./seven/${file}.js`);
};

/** This has to happen before anything imports `@pure-program/typescript`. */
export const chooseSmall = (transpileModule: TranspileModule): void => {
  const small: Record<PropertyKey, unknown> = { sys: system, findConfigFile, transpileModule };
  choose(new Proxy(small, { get: (_, name) => small[name] ?? Reflect.get(load("index").seven, name) }) as unknown as typeof ts);
};

/** Ends the processes of TypeScript, if there are any. */
export const closeAll = (): void => {
  if (isLoaded) load("session").closeAll();
};
