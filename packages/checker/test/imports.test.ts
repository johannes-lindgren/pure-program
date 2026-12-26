/** Programs that need the analysis of nothing but what an import runs, see `crates/analysis/src/callees/closed.rs`. */
import { expect, test } from "vitest";
import { effectsOfAll } from "./effects-of.js";
import { commonJs, impure, modules, pure } from "./import-programs.js";
import type { Module } from "./modules.js";

const packagesFor = (programs: readonly string[], start = ""): Record<string, Module> =>
  Object.fromEntries(programs.map((code) => [code, { "index.js": start + code, ...(code.includes("./module/") ? modules : commonJs) }]));

test.each(effectsOfAll(packagesFor(impure, "const fx=()=>{globalThis.hit=1};\n"), ["node"]))("this does something: %s", (_, effects) => expect(effects).not.toEqual([]));

test.each(effectsOfAll(packagesFor(pure), ["node"]))("this does nothing: %s", (_, effects) => expect(effects).toEqual([]));
