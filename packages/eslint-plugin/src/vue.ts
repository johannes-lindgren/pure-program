import { vue as settings } from "@pure-program/presets";
import { correctness } from "./correctness.js";

/** What the rules need to know about Vue. */
export const vue = { settings: { "pure-program": settings }, rules: correctness.rules } as const;
