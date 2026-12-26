/** What the tests that install the packages have in common. */
import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const PACKAGES = join(import.meta.dirname, "../packages");
const isWindows = process.platform === "win32";

/** Runs a command, and returns what it prints. With `canFail`, also if it fails. */
export const run = (folder, command, args, { canFail = false } = {}) => {
  // On Windows, package managers are scripts, which only a shell can start. A shell needs quotes around spaces.
  const [file, rest] = isWindows ? [[command, ...args].map((arg) => (/^[\w@./:=-]+$/.test(arg) ? arg : `"${arg}"`)).join(" "), []] : [command, args];
  try {
    return execFileSync(file, rest, { cwd: folder, encoding: "utf8", shell: isWindows, stdio: ["ignore", "pipe", "pipe"], env: { ...process.env, COREPACK_ENABLE_DOWNLOAD_PROMPT: "0", COREPACK_NPM_REGISTRY: "https://registry.npmjs.org" } });
  } catch (error) {
    if (canFail && typeof error.status === "number") return error.stdout;
    throw new Error(`${command} ${args.join(" ")} failed in ${folder}\n${error.stdout}\n${error.stderr}`);
  }
};

export const read = (...path) => JSON.parse(readFileSync(join(...path), "utf8"));
export const write = (content, ...path) => writeFileSync(join(...path), typeof content === "string" ? content : `${JSON.stringify(content, null, 2)}\n`);

/** Packs what is published, and returns the file for each package. */
export const pack = (folder) =>
  Object.fromEntries(
    readdirSync(PACKAGES)
      .filter((name) => !read(PACKAGES, name, "package.json").private)
      .map((name) => {
        const { filename } = JSON.parse(run(join(PACKAGES, name), "pnpm", ["pack", "--json", "--pack-destination", folder]));
        return [read(PACKAGES, name, "package.json").name, `file:${filename.replaceAll("\\", "/")}`];
      }),
  );
