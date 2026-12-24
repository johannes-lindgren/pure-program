// wasm-pack writes a .gitignore that would also keep the files out of the npm package.
import { rmSync } from "node:fs";

rmSync(new URL("../wasm/.gitignore", import.meta.url), { force: true });
