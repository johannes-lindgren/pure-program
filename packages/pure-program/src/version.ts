/** The version of this package. In a file of its own, so that a check loads nothing else for it. */
import { readFileSync } from "node:fs";
import { join } from "node:path";

export const VERSION = (JSON.parse(readFileSync(join(import.meta.dirname, "../package.json"), "utf8")) as { version: string }).version;
