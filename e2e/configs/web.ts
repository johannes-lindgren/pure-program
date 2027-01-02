import effects from "@repo/effects";
import { browser, defineConfig, react } from "pure-program";

export default defineConfig({
  extends: [react],
  effects: {
    platform: browser,
    packages: [
      effects,
      {
        "*.css": { import: { effects: [] } },
        mitt: { functions: { default: { effects: [], returns: "new", reviewed: "3.0.1" } } },
        "fp-ts/function": { functions: { pipe: { effects: [] } } },
      },
    ],
  },
});
