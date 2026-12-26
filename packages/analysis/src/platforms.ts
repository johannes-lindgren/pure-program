/** What browsers, Node.js and Cloudflare Workers add to JavaScript. This is apart from the analysis, because the config needs it too. */

/** In the order in which effect files have them, after the first one. */
const NAMES = ["browser", "node", "cloudflare"] as const;

export type PlatformName = (typeof NAMES)[number];

/** Something that code runs on, for the setting `platform`. */
export interface Platform {
  readonly name: PlatformName;
}

/** Browsers, with the DOM. */
export const browser: Platform = { name: "browser" };

/** Node.js, with its modules such as `node:fs`. */
export const node: Platform = { name: "node" };

/** Cloudflare Workers, with its modules such as `cloudflare:workers`. With the flag `nodejs_compat`, use `[cloudflare, node]`. */
export const cloudflare: Platform = { name: "cloudflare" };

/** What code runs on: `browser`, or `[node, browser]` for tests in Node.js with a DOM. The first one decides which build of a library counts. */
export type Platforms = Platform | readonly [Platform, ...Platform[]];

/** The same, checked, and by name. The others follow the first one in a fixed order, so that two lists can be compared. */
export type PlatformNames = readonly PlatformName[];

const isName = (value: unknown): value is PlatformName => NAMES.some((name) => name === value);

const inOrder = (names: PlatformNames): PlatformNames => {
  const [first] = names;
  return NAMES.filter((name) => name === first).concat(NAMES.filter((name) => name !== first && names.includes(name)));
};

export const isPlatformNames = (value: unknown): value is PlatformNames =>
  Array.isArray(value) && value.length > 0 && value.every(isName) && inOrder(value).join() === value.join();

const nameIn = (value: unknown): unknown => (typeof value === "object" && value !== null && "name" in value ? value.name : undefined);

/** Undefined if this is something else. */
export const platformsIn = (value: unknown): PlatformNames | undefined => {
  const names = (Array.isArray(value) ? value : [value]).map(nameIn);
  return names.length > 0 && names.every(isName) ? inOrder(names) : undefined;
};

/** Where the types of a platform are, for code that comes without types. It cannot exist, because it is in the place of a file. */
export const PLATFORM_FOLDER = "/__platform__/";
