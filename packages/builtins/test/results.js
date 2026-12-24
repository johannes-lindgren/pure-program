// Prints what every built-in gives for its samples. Used by behaviour.test.js.
import { results } from "./harness.js";

process.on("unhandledRejection", () => {});
process.stdout.write(JSON.stringify(await results()));
