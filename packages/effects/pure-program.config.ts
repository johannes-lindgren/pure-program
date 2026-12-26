import { browser, defineConfig } from "pure-program";

/** For `pnpm generate`. */
export default defineConfig({ environment: browser, effects: "./index.json" });
