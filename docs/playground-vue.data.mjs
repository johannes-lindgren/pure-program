// The files that the checker reads for code with Vue. They are not in playground.data.mjs, because they are large.
import { globSync, readFileSync, realpathSync } from "node:fs";
import { join } from "node:path";

const MAPPER = "@vue/content-mapper";
/** No declaration of Vue needs these. */
const IS_LEFT_OUT = /^@vue\/(compiler-sfc|server-renderer)$/;
/** Without the builds for other environments. */
const USED = ["package.json", "index.{js,d.ts}", "dist/*.d.{ts,mts}", "dist/*.esm-bundler.js", "jsx-runtime/{package.json,index.d.ts}", "{lib/index,typings/*}.d.ts"];

const read = (name, folder, patterns) => globSync(patterns, { cwd: folder }).map((path) => [`${name}/${path.replaceAll("\\", "/")}`, readFileSync(join(folder, path), "utf8")]);

export default {
  load: () => {
    const modules = join(import.meta.dirname, "node_modules");
    const files = Object.fromEntries(read(MAPPER, join(modules, MAPPER), ["package.json", "types/*.d.ts"]));
    const add = (name, modules) => {
      if (IS_LEFT_OUT.test(name) || `${name}/package.json` in files) return;
      const folder = realpathSync(join(modules, name));
      Object.assign(files, Object.fromEntries(read(name, folder, USED)));
      // pnpm installs dependencies next to the package.
      for (const dependency of Object.keys(JSON.parse(files[`${name}/package.json`]).dependencies ?? {})) add(dependency, folder.slice(0, -name.length - 1));
    };
    add("vue", modules);
    return files;
  },
};
