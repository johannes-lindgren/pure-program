import { expect, test } from "vitest";
import { effectsOfAll } from "./effects-of.js";
import { notProven } from "./modules.js";

test.each(effectsOfAll(notProven))("%s", (_, effects) => expect(effects).not.toEqual([]));
