/** What browsers, Node.js and Cloudflare Workers add to JavaScript. This is apart from the analysis, because the config needs it too. */

/** In the order in which effect files have them, after the first one. */
const NAMES = ["browser", "node", "cloudflare"] as const;

export type EnvironmentName = (typeof NAMES)[number];

/** Something that code runs on, for the setting `environment`. */
export interface Environment {
  readonly name: EnvironmentName;
}

/** Browsers, with the DOM. */
export const browser: Environment = { name: "browser" };

/** Node.js, with its modules such as `node:fs`. */
export const node: Environment = { name: "node" };

/** Cloudflare Workers, with its modules such as `cloudflare:workers`. With the flag `nodejs_compat`, use `[cloudflare, node]`. */
export const cloudflare: Environment = { name: "cloudflare" };

/** What code runs on: `browser`, or `[node, browser]` for tests in Node.js with a DOM. The first one decides which build of a library counts. */
export type Environments = Environment | readonly [Environment, ...Environment[]];

/** The same, checked, and by name. The others follow the first one in a fixed order, so that two lists can be compared. */
export type EnvironmentNames = readonly EnvironmentName[];

const isName = (value: unknown): value is EnvironmentName => NAMES.some((name) => name === value);

const inOrder = (names: EnvironmentNames): EnvironmentNames => {
  const [first] = names;
  return NAMES.filter((name) => name === first).concat(NAMES.filter((name) => name !== first && names.includes(name)));
};

export const isEnvironmentNames = (value: unknown): value is EnvironmentNames =>
  Array.isArray(value) && value.length > 0 && value.every(isName) && inOrder(value).join() === value.join();

const nameIn = (value: unknown): unknown => (typeof value === "object" && value !== null && "name" in value ? value.name : undefined);

/** Undefined if this is something else. */
export const environmentsIn = (value: unknown): EnvironmentNames | undefined => {
  const names = (Array.isArray(value) ? value : [value]).map(nameIn);
  return names.length > 0 && names.every(isName) ? inOrder(names) : undefined;
};

/** Where the types of an environment are, for code that comes without types. It cannot exist, because it is in the place of a file. */
export const ENVIRONMENT_FOLDER = "/__environment__/";
