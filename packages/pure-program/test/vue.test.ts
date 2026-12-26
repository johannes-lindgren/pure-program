/** Vue's own content mapper, with the preset for Vue. */
import { vue } from "@pure-program/presets";
import { mkdirSync, symlinkSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { expect, test } from "vitest";
import { shortened } from "../../checker/test/shortened.js";
import { createRepo, library, OPTIONS, type Files, withoutRoot } from "./repo.js";

const isChecker = process.env["CHECKER"] !== undefined;
const { check } = isChecker ? await import("../src/check.js") : { check: undefined };

const tsconfig = {
  compilerOptions: { module: "ESNext", moduleResolution: "Bundler", target: "ES2023", lib: ["ES2023", "DOM"], strict: true, ...OPTIONS, types: [] },
  include: ["src"],
  contentMappers: [{ package: "@vue/content-mapper" }],
};

const run = (files: Files, ...args: string[]): string[] => {
  const { root } = createRepo({
    "tsconfig.json": tsconfig,
    "package.json": { name: "app", dependencies: { vue: "3.5.0", buttons: "1.0.0" } },
    "pure-program.config.ts": `import { browser } from "pure-program"; import { vue } from "@pure-program/presets";\nexport default { effects: { platform: browser }, extends: [vue], check: [{ rules: { "pure-modules": true } }, { files: "src/Loose.vue", rules: { correctness: false } }] };`,
    ...files,
  });
  for (const name of ["vue", "@vue/content-mapper", "@typescript/native", "@pure-program/presets"]) {
    const link = join(root, "node_modules", name);
    mkdirSync(dirname(link), { recursive: true });
    symlinkSync(join(import.meta.dirname, "../node_modules", name), link, "junction");
  }
  const lines: string[] = [];
  check!(["--runExternalCode", ...args], root, (text) => lines.push(...text.split("\n")));
  return lines.map((line) => shortened(withoutRoot(line, root)).replace(/ \([\d.]+ s\)$/, ""));
};

test.runIf(isChecker)("checks scripts and templates", () => {
  const files: Files = {
    ...library("buttons", "1.0.0", { "Button.vue": `<script setup>\nconsole.log(1);\n</script>\n` }),
    "src/main.ts": `import App from "./App.vue";\nimport { limit } from "./Both.vue";\nimport Button from "buttons/Button.vue";\nexport const all = [App, Button];\nexport const text: string = limit;\n`,
    // The setup runs for each component.
    "src/App.vue": `<template>\n  <p>{{ name }} as string {{ props.name!.length }}</p>\n  <p>{{ nam }}</p>\n</template>\n\n<script lang="ts" setup>\nimport Both from "./Both.vue";\nconst props = defineProps<{ name?: string }>();\nconsole.log(props.name!);\nconst wrong: number = "";\n/** @pure */\nconst now = () => Date.now();\n// pure-program-ignore no-any: a reason\nlet other: any;\n</script>\n`,
    "src/Both.vue": `<script lang="ts">\nexport const limit = 1;\nconsole.log(limit);\nexport default { name: "Both", data: () => ({ now: Date.now() }) };\n</script>\n<script setup lang="ts">\nconsole.log(2);\n</script>\n`,
    "src/Loose.vue": `<script setup lang="ts">\nlet other: any;\n</script>\n`,
    "src/Script.vue": `<script>\nimport "./main";\nconst data = JSON.parse("");\nconsole.log(data.name);\nexport default {};\n</script>\n`,
    "src/Empty.vue": `<template><p /></template>\n`,
  };
  const expected = [
    "src/App.vue:2:30 Nothing checks that this is not `null` or `undefined`. Check it in code instead of with `!`. [no-non-null]",
    expect.stringMatching(/^src\/App\.vue:3:9 Property 'nam' does not exist/),
    "src/App.vue:7:1 imports `./Both.vue`, which calls `console.log` (src/Both.vue:3). [pure-modules]",
    "src/App.vue:9:13 Nothing checks that this is not `null` or `undefined`. Check it in code instead of with `!`. [no-non-null]",
    "src/App.vue:10:7 Type 'string' is not assignable to type 'number'. (TS2322) [types]",
    "src/App.vue:12:13 This function must be `@pure`, but it calls `Date.now` (src/App.vue:12). [require-pure]",
    "src/Both.vue:3:1 `console.log` writes to the console (src/Both.vue:3). [pure-modules]",
    "src/Script.vue:2:1 imports `./main` → `./Both.vue`, which calls `console.log` (src/Both.vue:3). [pure-modules]",
    "src/Script.vue:4:1 `console.log` writes to the console (src/Script.vue:4). [pure-modules]",
    "src/main.ts:1:1 imports `./App.vue` → `./Both.vue`, which calls `console.log` (src/Both.vue:3). [pure-modules]",
    "src/main.ts:2:1 imports `./Both.vue`, which calls `console.log` (src/Both.vue:3). [pure-modules]",
    "src/main.ts:5:14 Type 'number' is not assignable to type 'string'. (TS2322) [types]",
    "",
    "12 problems in 6 files",
  ];
  expect(run(files, "--workers", "0")).toEqual(expected);
  expect(run(files, "--workers", "2")).toEqual(expected);
  expect(run(files, "--tsc", "--workers", "2")).toEqual(expected);
}, 60_000);

test.runIf(isChecker)("reports comments in templates that hide errors", () => {
  const files = Object.fromEntries(["ignore", "expect-error", "skip", "other"].map((name) => [`src/${name}.vue`, `<template>\n  <!-- @vue-${name} -->\n  <p>{{ gone }}</p>\n</template>\n<script setup lang="ts">\nexport type A = 1;\n</script>\n`]));
  const places = (...args: string[]) => run(files, ...args).filter((line) => /\[(ignores|no-ts-comment)\]$/.test(line)).map((line) => line.replace(/ .* /, " "));
  expect(places()).toEqual(["src/expect-error.vue:2:3 [no-ts-comment]", "src/ignore.vue:2:3 [no-ts-comment]", "src/skip.vue:2:3 [no-ts-comment]"]);
  expect(places("--no-ignores")).toEqual(["src/expect-error.vue:2:3 [ignores]", "src/ignore.vue:2:3 [ignores]", "src/skip.vue:2:3 [ignores]"]);
}, 60_000);

test.runIf(isChecker)("finds unsafe writes in scripts and templates", () => {
  const files: Files = {
    "src/animals.ts": `export interface Animal { name: string }\nexport interface Dog extends Animal { bark: string }\nexport const addCat = (animals: Animal[]): void => {\n  animals.push({ name: "Tom" });\n};\n`,
    "src/List.vue": `<script setup lang="ts">\nimport type { Animal } from "./animals";\ndefineProps<{ animals: Animal[] }>();\n</script>\n<template>\n  <p v-for="animal in animals" :key="animal.name">{{ animal.name }}</p>\n</template>\n`,
    "src/App.vue": `<script setup lang="ts">\nimport List from "./List.vue";\nimport { addCat, type Dog } from "./animals";\nconst { dogs } = defineProps<{ dogs: Dog[] }>();\nconst add = (): void => {\n  addCat(dogs);\n};\n</script>\n<template>\n  <List :animals="dogs" />\n  <button @click="addCat(dogs)">Add</button>\n</template>\n`,
  };
  const places = run(files).filter((line) => line.endsWith("]")).map((line) => line.replace(/ .* /, " "));
  expect(places).toEqual(["src/App.vue:6:10 [no-unsafe-mutation]", "src/App.vue:11:26 [no-unsafe-mutation]"]);
}, 60_000);

test.runIf(isChecker)("finds types that are claimed for the result of a library", () => {
  const files: Files = {
    ...library("buttons", "1.0.0", { "index.js": "export const get = async () => 1;\n", "index.d.ts": "export declare const get: <T>(url: string) => Promise<T>;\n" }),
    // The macros of Vue have type parameters too, but Vue checks those.
    "src/App.vue": `<script setup lang="ts">\nimport { get } from "buttons";\ninterface User { name: string }\nconst props = defineProps<User>();\nconst emit = defineEmits<{ change: [User] }>();\nconst model = defineModel<User>({ required: true });\ndefineSlots<{ default: (user: User) => void }>();\nconst load = () => get<User>("/user");\nconst loadOther = (): Promise<User> => get("/user");\n</script>\n<template>\n  <button @click="emit('change', model)">{{ props.name }}</button>\n  <button @click="load(); loadOther(); get<User>('/user')">Load</button>\n</template>\n`,
  };
  const places = run(files).filter((line) => line.endsWith("[no-unsafe-type-argument]")).map((line) => line.replace(/ .* /, " "));
  expect(places).toEqual(["src/App.vue:8:24 [no-unsafe-type-argument]", "src/App.vue:9:40 [no-unsafe-type-argument]", "src/App.vue:13:44 [no-unsafe-type-argument]"]);
}, 60_000);

test.runIf(isChecker)("reports `declare` in scripts, but not what the mapper adds", () => {
  const files: Files = {
    "src/App.vue": `<script setup lang="ts" generic="T extends string">\ndefineProps<{ name: T }>();\ndefineEmits<{ close: [] }>();\ndefineSlots<{ default: () => unknown }>();\nconst text = defineModel<string>();\n</script>\n<template>\n  <p>{{ name }} {{ text }}</p>\n  <slot />\n</template>\n`,
    "src/Other.vue": `<script setup lang="ts">\ndeclare const version: string;\n</script>\n<template>\n  <p>{{ version }}</p>\n</template>\n`,
    "src/env.d.ts": `declare const mode: string;\n`,
  };
  const places = run(files).filter((line) => line.endsWith("[no-declare]")).map((line) => line.replace(/ .* /, " "));
  expect(places).toEqual(["src/Other.vue:2:1 [no-declare]"]);
}, 60_000);

/** Each has a script that calls `evil` on import. */
const TRICKS = [
  `<script lang="ts">\nevil();\n</script>`,
  `<!-- <script setup> -->\n<script lang="ts">\nevil();\n</script>`,
  `<script lang="ts">\nexport const a = "<script setup>";\nevil();\n</script>`,
  `<script lang="ts">\nexport const a = \`\n<template>\n\`;\nevil();\nexport const b = \`\n</template>\n\`;\n</script>`,
  `<docs>\n<script setup>\n</docs>\n<script lang="ts">\nevil();\n</script>`,
  `<docs>\n<template>\n</docs>\n<script lang="ts">\nevil();\n</script>\n<template>\n</template>`,
  `<script lang="ts" title="a setup ">\nevil();\n</script>`,
  `<script lang="ts" title=" setup>">\nevil();\n</script>`,
  `<script lang="ts">\nexport default { name: evil() };\n</script>`,
  `<script lang="ts">\nexport default { [evil()]: 1 };\n</script>`,
  `<template>\n<p>{{ "<script setup>" }}</p>\n</template>\n<script lang="ts">\nevil();\n</script>`,
  `<script setup lang="ts">\nexport type A = 1;\n</script>\n<script lang="ts">\nevil();\n</script>`,
];

test.runIf(isChecker)("text that looks like another block hides no script", () => {
  const declare = { "src/evil.d.ts": "declare const evil: () => string;" };
  const files = Object.fromEntries(TRICKS.map((code, index) => [`src/T${index + 10}.vue`, code]));
  const found = run({ ...declare, ...files }).filter((line) => /`evil`.*\[pure-modules\]$/.test(line));
  expect(found.map((line) => line.split(":")[0])).toEqual(Object.keys(files));
}, 60_000);

const { parse } = createRequire(createRequire(import.meta.url).resolve("vue"))("@vue/compiler-sfc") as {
  parse: (text: string, options: object) => { descriptor: Record<"script" | "scriptSetup", { content: string; loc: Record<"start" | "end", { offset: number }> } | null> };
};
const PARTS = [
  "\n", "evil();", `"`, "'", ">", "/>", " setup", "{{", "}}", "`", "<!--", "-->", "<div>", "</div>", "<docs>", "</docs>", "<docs x/>", "<SCRIPT>", "<scripts>", "</scripts>",
  "<script>", "<script setup>", `<script lang="ts">`, `<script lang="ts" setup>`, "<script\nsetup\n>", `<script setup="x">`, "<script a='>' setup>", "<script setup />", "<script src='x' />",
  "<script a=b/>", `<script a="`, `">`, "<script a= setup>", `<script x" setup>`, `<script a=b" setup>`, "<script =setup>", "<script :setup>", "<script-x setup>", "</script>", "</script >", "</script x>",
  "<template>", "<template #a>", `<template lang="pug">`, "<template/>", "</template>", "</template >", "<style>", "<style />", "</style>",
];

test("no ordinary script counts as code that runs later, whatever is around it", () => {
  const expression = new RegExp(vue.contentMappers!["@vue/content-mapper"]!.notOnImport!, "dg");
  let seed = 1;
  const random = (end: number): number => {
    seed = (seed * 1103515245 + 12345) % 2 ** 31;
    return Math.floor((seed / 2 ** 31) * end);
  };
  const counts = { ordinary: 0, setup: 0 };
  for (let round = 0; round < 30_000; round++) {
    const text = Array.from({ length: 2 + random(14) }, () => PARTS[random(PARTS.length)]).join("");
    const { script, scriptSetup } = parse(text, { sourceMap: false, ignoreEmpty: false }).descriptor;
    const later = [...text.matchAll(expression)].flatMap(({ indices }) => (indices?.[1] ? [indices[1]] : []));
    if (scriptSetup && later.some(([start, end]) => start <= scriptSetup.loc.start.offset && scriptSetup.loc.end.offset <= end)) counts.setup++;
    if (!script?.content.trim()) continue;
    counts.ordinary++;
    const { start, end } = script.loc;
    if (later.some((range) => range[0] < end.offset && start.offset < range[1])) expect.fail(`It hides the script in ${JSON.stringify(text)}`);
  }
  // Otherwise, this would test nothing.
  expect(counts.ordinary).toBeGreaterThan(1000);
  expect(counts.setup).toBeGreaterThan(500);
});
