import effects from "@repo/effects";
import { browser, defineConfig } from "pure-program";

export default defineConfig({ effects: { platform: browser, packages: effects } });
