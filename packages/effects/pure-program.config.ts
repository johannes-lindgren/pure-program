import { browser, defineConfig } from "pure-program";

/** For `pnpm generate`. */
export default defineConfig({ effects: { platform: browser, packages: "./index.json" } });
