import effects from "@repo/effects";
import { defineConfig, react, withChanges, type Effects } from "pure-program";

const own: Effects = {
  "*.css": { import: { effects: [] } },
  mitt: withChanges(effects.mitt, { functions: { default: { effects: [], throws: false, mutates: [], returns: "new", reviewed: "3.0.1" } } }),
};

export default defineConfig({ extends: [react], effects: { ...effects, ...own, "fp-ts/function": withChanges(effects["fp-ts/function"], { functions: { pipe: { effects: [], throws: false, mutates: [] } } }) } });
