import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

export const ROOT = join(import.meta.dirname, "..");

export const readJson = (path) => JSON.parse(readFileSync(path, "utf8"));

/** The packages that are published, each after the ones it needs. */
export const publishedPackages = () => {
  const packages = new Map(
    readdirSync(join(ROOT, "packages"))
      .map((name) => join(ROOT, "packages", name))
      .map((folder) => ({ folder, manifest: readJson(join(folder, "package.json")) }))
      .filter(({ manifest }) => !manifest.private)
      .map((entry) => [entry.manifest.name, entry]),
  );
  const sorted = new Set();
  const add = (entry) => {
    const { dependencies, optionalDependencies, peerDependencies } = entry.manifest;
    for (const name of Object.keys({ ...dependencies, ...optionalDependencies, ...peerDependencies })) {
      if (packages.has(name)) add(packages.get(name));
    }
    sorted.add(entry);
  };
  for (const entry of packages.values()) add(entry);
  return [...sorted];
};

/**
 * Where the checker in a package runs, which npm uses to install only the right one. It is not in the package.json
 * itself, because pnpm would then warn about the other systems in each command.
 */
export const systemOf = ({ name }) => {
  const [, os, cpu] = /^@pure-program\/checker-(\w+)-(\w+)$/.exec(name) ?? [];
  return os && { os: [os], cpu: [cpu], ...(os === "linux" && { libc: ["glibc"] }) };
};

const WASM = "@pure-program/checker-wasm";

/**
 * The checker as WebAssembly is only used if someone installs it, and needs the same version. pnpm lets a package find it
 * only if everything between that package and the project names it too. It is not in the package.json itself, because pnpm
 * would then install it here, and all tests would use it.
 */
export const peersOf = ({ name, peerDependencies, peerDependenciesMeta }, version) =>
  ["@pure-program/checker", "@pure-program/eslint-plugin", "@pure-program/oxlint-plugin", "pure-program"].includes(name) && {
    peerDependencies: { ...peerDependencies, [WASM]: version },
    peerDependenciesMeta: { ...peerDependenciesMeta, [WASM]: { optional: true } },
  };

/** Whether this is the checker for another system or as WebAssembly, which only the release workflow builds. */
export const isWithoutProgram = ({ folder, manifest }) => manifest.name.startsWith("@pure-program/checker-") && !manifest.files.every((name) => existsSync(join(folder, name)));

/** The versions of a package on npm. None when the package does not exist. */
export const publishedVersions = async (name) => {
  const response = await fetch(`https://registry.npmjs.org/${name.replace("/", "%2f")}`, { headers: { "cache-control": "no-cache" } });
  if (response.status === 404) return [];
  if (!response.ok) throw new Error(`npm answered ${response.status} for ${name}`);
  const { versions = {}, time = {} } = await response.json();
  // `time` also has the versions that were removed, which can never be used again.
  return [...new Set([...Object.keys(versions), ...Object.keys(time)])];
};
