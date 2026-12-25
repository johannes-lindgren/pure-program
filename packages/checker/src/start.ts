/** Prepares TypeScript for a check. Import this before everything else. */
import { spawnSync } from "node:child_process";
import { chooseSmall } from "@pure-program/typescript/small";
import { findProgram } from "./program.js";

// The checker can do this too, and starts faster than the official TypeScript.
chooseSmall((input, options) => {
  const { status, error, stdout, stderr } = spawnSync(findProgram(), ["--transpile"], { input: JSON.stringify({ input, options }), encoding: "utf8", maxBuffer: 2 ** 30 });
  if (error) throw error;
  if (status !== 0) throw new Error(`The config cannot be read: ${stderr.trim()}`);
  return JSON.parse(stdout);
});
