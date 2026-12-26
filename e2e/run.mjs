/**
 * Installs the packages as a user would, in a repository of its own, and runs
 * the command, the type check and ESLint there. Nothing is linked to this
 * repository, so this also tests what each package exports and contains.
 *
 *     pnpm e2e               With pnpm, npm, and yarn with and without Plug'n'Play
 *     pnpm e2e npm --keep    With one of them, and leave the folder there
 */
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const HERE = import.meta.dirname;
const PACKAGES = join(HERE, "../packages");
const managers = process.argv.slice(2).filter((name) => !name.startsWith("-"));
const isKept = process.argv.includes("--keep");

const run = (folder, command, args, { canFail = false } = {}) => {
  try {
    return execFileSync(command, args, { cwd: folder, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], env: { ...process.env, COREPACK_ENABLE_DOWNLOAD_PROMPT: "0", COREPACK_NPM_REGISTRY: "https://registry.npmjs.org" } });
  } catch (error) {
    if (canFail) return error.stdout;
    throw new Error(`${command} ${args.join(" ")} failed in ${folder}\n${error.stdout}\n${error.stderr}`);
  }
};

const read = (...path) => JSON.parse(readFileSync(join(...path), "utf8"));
const write = (content, ...path) => writeFileSync(join(...path), typeof content === "string" ? content : `${JSON.stringify(content, null, 2)}\n`);

/** Packs what is published, and returns the file for each package. */
const pack = (folder) =>
  Object.fromEntries(
    readdirSync(PACKAGES)
      .filter((name) => !read(PACKAGES, name, "package.json").private)
      .map((name) => {
        const { filename } = JSON.parse(run(join(PACKAGES, name), "pnpm", ["pack", "--json", "--pack-destination", folder]));
        return [read(PACKAGES, name, "package.json").name, `file:${filename}`];
      }),
  );

/** How each package manager is told to use files instead of what is on npm, where these packages are not. */
const setUp = {
  pnpm: (root, files) => {
    const { workspaces, ...content } = read(root, "package.json");
    write({ ...content, packageManager: "pnpm@10.28.0", pnpm: { overrides: files } }, root, "package.json");
    write(`packages:\n${workspaces.map((name) => `  - ${name}\n`).join("")}`, root, "pnpm-workspace.yaml");
    return { install: ["pnpm", ["install", "--no-frozen-lockfile"]], exec: (name, ...args) => ["pnpm", ["exec", name, ...args]] };
  },
  npm: (root, files) => {
    const content = read(root, "package.json");
    // npm wants the same thing in both places.
    write({ ...content, packageManager: "npm@10.9.9", devDependencies: { ...content.devDependencies, ...files }, overrides: files }, root, "package.json");
    return { install: ["npm", ["install", "--no-audit", "--no-fund"]], exec: (name, ...args) => ["npx", ["--no-install", name, ...args]] };
  },
  yarn: (root, files, linker = "node-modules") => {
    write({ ...read(root, "package.json"), packageManager: "yarn@4.6.0", resolutions: files }, root, "package.json");
    // Yarn does not read these from the environment itself.
    const { HTTPS_PROXY: proxy, NODE_EXTRA_CA_CERTS: certificates } = process.env;
    const lines = [`nodeLinker: ${linker}`, "enableImmutableInstalls: false", ...(proxy ? [`httpsProxy: "${proxy}"`] : []), ...(certificates ? [`httpsCaFilePath: "${certificates}"`] : [])];
    write(`${lines.join("\n")}\n`, root, ".yarnrc.yml");
    return { install: ["corepack", ["yarn", "install"]], exec: (name, ...args) => ["corepack", ["yarn", "run", "-T", name, ...args]] };
  },
  // Without a folder `node_modules`: packages stay in zip files.
  "yarn-pnp": (root, files) => setUp.yarn(root, files, "pnp"),
};

const test = (manager, folder, files) => {
  const root = join(folder, manager);
  cpSync(join(HERE, "repo"), root, { recursive: true });
  const { install, exec } = setUp[manager](root, files);
  // npm has no other way to say that a package is in the repository.
  const local = manager === "npm" ? "*" : "workspace:*";
  const web = read(root, "apps/web/package.json");
  write({ ...web, dependencies: { ...web.dependencies, "@shop/dates": local } }, root, "apps/web/package.json");
  const reinstall = () => run(root, ...install);
  const generateNow = (path, ...args) => run(join(root, path), ...exec("pure-program", "generate", ...args));
  /** TypeScript 7 cannot find packages with Plug'n'Play. The files that it writes with the other setting work for ESLint. */
  const generateElsewhere = (...args) => {
    const config = readFileSync(join(root, ".yarnrc.yml"), "utf8");
    write(config.replace("nodeLinker: pnp", "nodeLinker: node-modules"), root, ".yarnrc.yml");
    reinstall();
    const output = generateNow(...args);
    write(config, root, ".yarnrc.yml");
    for (const path of [".", "apps/web", "apps/old", "packages/dates", "packages/effects"]) rmSync(join(root, path, "node_modules"), { recursive: true, force: true });
    reinstall();
    return output;
  };
  const isPnp = manager === "yarn-pnp";
  const generate = isPnp ? generateElsewhere : generateNow;
  const lint = (path, ...args) =>
    JSON.parse(run(join(root, path), ...exec("eslint", ".", "--format", "json", ...args), { canFail: true }))
      .flatMap(({ filePath, messages }) => messages.map(({ line, message }) => `${filePath.slice(join(root, path).length + 1).replaceAll("\\", "/")}:${line} ${message}`))
      .sort();
  const check = (name, actual, expected) => {
    assert.deepEqual(actual, expected, `${manager}: ${name}`);
    console.log(`  ✓ ${name}`);
  };
  console.log(`${manager}, Node.js ${process.versions.node}`);
  const step = (name, action) => {
    const start = performance.now();
    const result = action();
    console.log(`  ✓ ${name} (${((performance.now() - start) / 1000).toFixed(1)} s)`);
    return result;
  };

  step("installs", reinstall);
  assert.equal(existsSync(join(root, "node_modules/eslint")), !isPnp);
  if (isPnp) assert.throws(() => generateNow(".", "--all"), /cannot find packages with Yarn Plug'n'Play yet/);

  // Before there is anything, the errors name the command.
  const first = lint("apps/web");
  assert(first.some((problem) => /No effects are known for `@floating-ui\/core` [\d.]+\. Run `pure-program generate @floating-ui\/core`\./.test(problem)), first.join("\n"));

  const output = step("generates", () => generate(".", "--all", "--out", "packages/effects"));
  assert.match(output, /so that your packages can import @repo\/effects/);
  assert.deepEqual(read(root, "packages/effects/index.json").clsx.map(({ version }) => version), ["2.1.1", "2.0.0"]);
  assert.deepEqual(read(root, "packages/effects/package.json").exports, { types: "./index.d.ts", default: "./index.json" });

  // What the output says to do, in each package.
  for (const app of ["web", "old"]) {
    const content = read(root, "apps", app, "package.json");
    content.devDependencies["@repo/effects"] = local;
    write(content, root, "apps", app, "package.json");
    cpSync(join(HERE, "configs", `${app}.ts`), join(root, "apps", app, "pure-program.config.ts"));
  }
  step("installs again", reinstall);
  step("describes an internal package", () => run(join(root, "packages/dates"), ...exec("tsc")) + generate("packages/dates", "."));
  for (const path of ["apps/web", "apps/old"]) step(`type checks ${path}`, () => run(join(root, path), ...exec("tsc", "--noEmit")));

  const expected = read(HERE, "expected.json");
  check("lints an app with its own config", lint("apps/web"), expected.web);
  const loose = join(root, "apps/web/src/loose.ts");
  write("export type Loose = any;\n", loose);
  const about = lint("apps/web", "--rule", "pure-program/no-any: error").filter((problem) => /loose|correctness/.test(problem));
  rmSync(loose);
  if (isPnp) assert(about.some((problem) => problem.includes("cannot find packages with Yarn Plug'n'Play yet")), about.join("\n"));
  else check("finds errors of correctness in ESLint", about, ["src/loose.ts:1 `any` turns off type checking. Use `unknown` instead, or the real type."]);
  if (!isPnp) {
    // The config of ESLint also has `pure-modules`.
    const problemsNow = () =>
      JSON.parse(run(join(root, "apps/web"), ...exec("pure-program", "check", "--format", "sarif"), { canFail: true }))
        .runs[0].results.map(({ message, locations: [{ physicalLocation }] }) => `${physicalLocation.artifactLocation.uri.split("/apps/web/").at(-1)}:${physicalLocation.region.startLine} ${message.text}`)
        .sort();
    const impure = expected.web.filter((problem) => problem.includes("must be `@pure`"));
    check("checks the app without ESLint", problemsNow(), impure);

    // Without the file, the command reads the libraries itself.
    const file = join(root, "apps/web/pure-program.config.ts");
    const config = readFileSync(file, "utf8");
    write(config.replace("{ ...effects, ", "{ "), file);
    check("checks the app without effect files", step("reads the libraries", problemsNow), impure);
    assert(existsSync(join(root, "apps/web/node_modules/.cache/pure-program/clsx.json")));
    assert(!existsSync(join(root, "node_modules/.cache/pure-program")));
    step("does not read them again", problemsNow);
    write(config, file);
  }
  check("uses the entry for the version that is installed", lint("apps/old"), expected.old);
  check("everything is up to date", generate("apps/web", "--all").trim().split("\n").at(-1), "Every effect file is up to date.");

  // Someone can change a package without a new version. With Plug'n'Play, those are in zip files.
  const library = ["apps/web", "."].map((path) => join(root, path, "node_modules/@floating-ui/core")).find((path) => existsSync(path));
  if (library !== undefined) {
    const [name] = read(root, "packages/effects/index.json")["@floating-ui/core"].files["."].names;
    const file = join(realpathSync(library), name);
    const code = readFileSync(file, "utf8");
    // pnpm shares the file with other projects, so it has to be a new one.
    const replace = (content) => {
      rmSync(file);
      writeFileSync(file, content);
    };
    replace(`${code}\nconsole.log("patched");\n`);
    const problems = lint("apps/web").filter((problem) => problem.includes("The effect file of `@floating-ui/core` is out of date: it was described with other files of `@floating-ui/core`"));
    assert(problems.length > 0, `${manager}: a patched library is not noticed`);
    replace(code);
    check("notices a patched library", lint("apps/web"), expected.web);
  }

  // The app can have files of its own.
  generate("apps/old", "--all", "--out", "effects");
  write(readFileSync(join(root, "apps/old/pure-program.config.ts"), "utf8").replace(/^import effects.*\n/, "").replace("{ effects }", '{ effects: "./effects/index.json" }'), root, "apps/old/pure-program.config.ts");
  check("lints an app with other versions", lint("apps/old"), expected.old);
  step("type checks them", () => run(join(root, "apps/old"), ...exec("tsc", "--noEmit")));

  // One config for the whole repository.
  cpSync(join(HERE, "configs/web.ts"), join(root, "pure-program.config.ts"));
  rmSync(join(root, "apps/web/pure-program.config.ts"));
  const { devDependencies, ...content } = read(root, "package.json");
  assert(Object.hasOwn(devDependencies, "@repo/effects"));
  check("lints with one config in the root", lint("apps/web"), expected.web);

  // The settings of ESLint can have the same map.
  rmSync(join(root, "pure-program.config.ts"));
  const file = join(root, "apps/web/eslint.config.js");
  const settings = '{ ...react, effects: { ...effects, ...react.effects, "*.css": pure, mitt: pure, "fp-ts/function": pure } }';
  write(`import effects from "@repo/effects" with { type: "json" };\nimport { react } from "pure-program";\nconst pure = { import: { effects: [] }, functions: { "*": { effects: [] } } };\n${readFileSync(file, "utf8").replace("(import.meta.dirname)", `(import.meta.dirname, ${settings})`)}`, file);
  check("lints with the map in the settings of ESLint", lint("apps/web"), expected.web);
};

const folder = realpathSync(mkdtempSync(join(tmpdir(), "pure-program-e2e-")));
try {
  const tarballs = join(folder, "packed");
  mkdirSync(tarballs);
  const files = pack(tarballs);
  for (const manager of managers.length > 0 ? managers : Object.keys(setUp)) test(manager, folder, files);
} finally {
  if (isKept) console.log(folder);
  else rmSync(folder, { recursive: true, force: true });
}
