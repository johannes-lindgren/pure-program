import { expect, test } from "vitest";
import { effectsOf } from "./effects-of.js";
import { notProven } from "./modules.js";

test.each(Object.entries(notProven))("%s", (_, module) => expect(effectsOf(module)).not.toEqual([]));
