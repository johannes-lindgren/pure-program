/**
 * TypeScript, as the analysis uses it. This is version 6, unless
 * `@pure-program/typescript/seven` was imported before.
 */
import { createRequire } from "node:module";
import { chosen } from "./dist/choice.js";

export default chosen() ?? createRequire(import.meta.url)("typescript");
