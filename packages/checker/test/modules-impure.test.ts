import { expect, test } from "vitest";
import { effectsOfAll } from "./effects-of.js";
import { impure } from "./modules.js";

test.each(effectsOfAll(impure))("%s", (_, effects) => expect(effects).not.toEqual([]));
