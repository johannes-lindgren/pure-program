import { expect, test } from "vitest";
import { effectsOf } from "./effects-of.js";
import { impure } from "./modules.js";

// In two files, so that they run at the same time.
const half = Math.ceil(Object.keys(impure).length / 2);
test.each(Object.entries(impure).slice(0, half))("%s", (_, module) => expect(effectsOf(module)).not.toEqual([]));
