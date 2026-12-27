// The examples of the playground. check-examples.mjs runs the command on them, and expects the errors in `reports`.

/** The project that the code belongs to. */
export const COMPILER_OPTIONS = {
  target: "ES2023",
  module: "ESNext",
  moduleResolution: "Bundler",
  lib: ["ES2023", "DOM"],
  types: [],
  noEmit: true,
  strict: true,
  noUncheckedIndexedAccess: true,
  exactOptionalPropertyTypes: true,
  noImplicitReturns: true,
  noImplicitOverride: true,
  noFallthroughCasesInSwitch: true,
  allowUnreachableCode: false,
  allowUnusedLabels: false,
};

/** What the code can import, besides its own files. */
export const LIBRARIES = ["base64-js", "currency-codes", "pure-parse"];

/** `check` in the config. All other rules are on by default. */
export const RULES = { "pure-modules": true };

/** @type {readonly { name: string, files: Readonly<Record<string, string>>, reports: readonly string[] }[]} */
export const EXAMPLES = [
  {
    name: "A library that throws",
    files: {
      "files.ts": `import { toByteArray } from "base64-js";

/** @pure */
export const sizeOf = (file: string): number => toByteArray(file).length;

// This is allowed, because the tag says so.
/** @effects throws */
export const firstByte = (file: string) => toByteArray(file)[0];`,
    },
    reports: ["require-pure"],
  },
  {
    name: "A hidden effect",
    files: {
      "cart.ts": `import { discount } from "./discount";

interface Item { price: number }

/** @pure */
export const total = (items: Item[]): number =>
  items.reduce((sum, item) => sum + item.price, 0) * discount();`,
      "discount.ts": `const isWeekend = () => new Date().getDay() % 6 === 0;

export const discount = () => (isWeekend() ? 0.9 : 1);`,
    },
    reports: ["require-pure"],
  },
  {
    name: "A mutation",
    files: {
      "items.ts": `interface Item { price: number }

/** @pure */
export const cheapest = (items: Item[]) =>
  items.sort((a, b) => a.price - b.price)[0];`,
    },
    reports: ["require-pure"],
  },
  {
    name: "A side effect on import",
    files: {
      "price.ts": `import { track } from "./analytics";

export const formatPrice = (price: number) => \`€\${price.toFixed(2)}\`;
export const buy = () => { track("buy"); };`,
      "analytics.ts": `const queue: string[] = [];
setInterval(() => queue.splice(0), 5000);

export const track = (event: string) => { queue.push(event); };`,
    },
    reports: ["pure-modules", "pure-modules"],
  },
  {
    name: "Incorrect types",
    files: {
      "user.ts": `interface User { name: string }

export const parseUser = (text: string) => JSON.parse(text) as User;

// This accepts \`{ name: 5 }\`.
export const isUser = (value: unknown): value is User =>
  typeof value === "object" && value !== null && "name" in value;`,
    },
    reports: ["no-assertion", "no-unsafe-type-guard"],
  },
  {
    name: "A library with an incorrect declaration",
    files: {
      "currency.ts": `import { numbers } from "currency-codes";

export const isKnown = (code: number) => numbers().includes(code);`,
    },
    reports: ["no-wrong-declaration"],
  },
  {
    name: "Validated data",
    files: {
      "user.ts": `import { isSuccess, object, parseNumber, parseString } from "pure-parse";

type User = {
  id: number;
  name: string;
};

const parseUser = object<User>({ id: parseNumber, name: parseString });

/** @effects network, throws */
export const loadUser = async (url: string): Promise<User> => {
  const response = await fetch(url);
  const result = parseUser(await response.json());
  if (!isSuccess(result)) throw new Error("Invalid user");
  return result.value;
};`,
    },
    reports: [],
  },
  {
    name: "A Vue component",
    files: {
      "Cart.vue": `<script setup lang="ts">
import { ref } from "vue";

interface Item { name: string; price?: number }

defineProps<{ items: Item[] }>();
const discount = ref(0.1);

/** @pure */
const reduce = (price: number) => price * (1 - discount.value);
</script>

<template>
  <p v-for="item in items" :key="item.name">
    {{ item.nme }}: €{{ reduce(item.price!) }}
  </p>
</template>`,
    },
    reports: ["no-non-null", "require-pure", "types"],
  },
];
