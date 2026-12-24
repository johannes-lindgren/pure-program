/**
 * The same check for more libraries: `pnpm check-more`, or `pnpm check-more urql`
 * for some of them. It installs them in `more/`, without running their scripts,
 * so they cost nothing in a normal install. `more.json` has what is expected, and
 * `pnpm check-more --update` changes that.
 */
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { check, isPure } from "./check.js";

const file = new URL("more.json", import.meta.url);
const folder = fileURLToPath(new URL("more/", import.meta.url));
const { pure, notPure, versions } = JSON.parse(readFileSync(file, "utf8"));

const manifest = `${JSON.stringify({ private: true, dependencies: versions }, null, 2)}\n`;
const isInstalled = existsSync(`${folder}node_modules`) && readFileSync(`${folder}package.json`, "utf8") === manifest;
if (!isInstalled) {
  mkdirSync(folder, { recursive: true });
  writeFileSync(`${folder}package.json`, manifest);
  const isWindows = process.platform === "win32";
  execFileSync("npm", ["install", "--ignore-scripts", "--no-audit", "--no-fund", "--legacy-peer-deps"], { cwd: folder, stdio: "inherit", shell: isWindows });
}

const args = process.argv.slice(2);
const isUpdate = args.includes("--update");
const chosen = args.filter((name) => name !== "--update");
const all = [...pure, ...notPure].sort();
const names = chosen.length > 0 ? chosen : all;
const found = await check(names, () => {}, `${folder}index.js`);

const lost = names.filter((name) => pure.includes(name) && !isPure(found[name]));
const gained = names.filter((name) => !pure.includes(name) && isPure(found[name]));
for (const name of lost) console.log(`no longer pure: ${name} (${found[name].join(", ")})`);
for (const name of gained) console.log(`now pure: ${name}`);
console.log(`${names.filter((name) => isPure(found[name])).length} of ${names.length} pass`);

if (isUpdate) {
  const passes = all.filter((name) => (found[name] ? isPure(found[name]) : pure.includes(name)));
  writeFileSync(file, `${JSON.stringify({ pure: passes, notPure: all.filter((name) => !passes.includes(name)), versions }, null, 2)}\n`);
} else if (lost.length + gained.length > 0) process.exitCode = 1;
