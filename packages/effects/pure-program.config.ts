import effects from "./index.js";
import { browser, defineConfig } from "pure-program";

/** For `pnpm generate`. */
export default defineConfig({ effects: { platform: browser, packages: effects } });
