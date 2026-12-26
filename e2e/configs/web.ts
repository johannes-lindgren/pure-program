import effects from "@repo/effects";
import { browser, defineConfig, react, withChanges, type PackageEffects } from "pure-program";

const own: PackageEffects = {
  "*.css": { import: { effects: [] } },
  mitt: withChanges(effects.mitt, { functions: { default: { effects: [], returns: "new", reviewed: "3.0.1" } } }),
};

export default defineConfig({
  extends: [react],
  effects: {
    platform: browser,
    packages: { ...effects, ...own, "fp-ts/function": withChanges(effects["fp-ts/function"], { functions: { pipe: { effects: [] } } }) },
  },
});
