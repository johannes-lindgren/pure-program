/** Which platforms the lists of functions are about. This is apart from those lists, so that nothing has to be read for it. */

/** In the order in which effect files have them, after the first one. */
export const PLATFORM_NAMES = ["browser", "node", "cloudflare"] as const;

export type PlatformName = (typeof PLATFORM_NAMES)[number];

/** The platforms whose functions are known. The first one decides which build of a library counts. The others follow in a fixed order, so that two lists can be compared. */
export type PlatformNames = readonly PlatformName[];

export const isPlatformName = (value: unknown): value is PlatformName => PLATFORM_NAMES.some((name) => name === value);

export const inOrder = (first: PlatformName, others: PlatformNames): PlatformNames => [first, ...PLATFORM_NAMES.filter((name) => name !== first && others.includes(name))];

export const isPlatformNames = (value: unknown): value is PlatformNames =>
  Array.isArray(value) && isPlatformName(value[0]) && value.every(isPlatformName) && inOrder(value[0], value).join() === value.join();

/** Where the types of a platform are, for code that comes without types. It cannot exist, because it is in the place of a file. */
export const PLATFORM_FOLDER = "/__platform__/";
