// The results of the benchmark: the newest ones from GitHub if documentation.yml has put them here, or else those in the repository.
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

const LATEST = join(import.meta.dirname, "benchmark-latest.json");
const COMMITTED = join(import.meta.dirname, "benchmark.json");

export default {
  watch: ["./benchmark*.json"],
  load: () => JSON.parse(readFileSync(existsSync(LATEST) ? LATEST : COMMITTED, "utf8")),
};
