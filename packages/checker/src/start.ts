/** Prepares TypeScript for a check. Import this before everything else. */
import { chooseSmall } from "@pure-program/typescript/small";
import { startChecker } from "./program.js";

// The checker can do this too, and starts faster than the official TypeScript.
chooseSmall((input, options) => {
  const { status, stdout, stderr } = startChecker(["--transpile"], JSON.stringify({ input, options }), { read: [], write: [] });
  if (status !== 0) throw new Error(`The config cannot be read: ${stderr.trim()}`);
  return JSON.parse(stdout);
});
