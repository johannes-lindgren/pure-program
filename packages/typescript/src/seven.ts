/**
 * Makes `@pure-program/typescript` give TypeScript 7. Import this first.
 *
 * TypeScript 7 is a program of its own, written in Go. Everything here asks it
 * through its API, and gives the answers in the shape that they had before, so
 * that the analysis is the same for both versions.
 */
import { choose } from "./choice.js";
import { seven } from "./seven/index.js";

choose(seven);

export { closeAll } from "./seven/session.js";
export { openProject, type OpenProject } from "./seven/program.js";
