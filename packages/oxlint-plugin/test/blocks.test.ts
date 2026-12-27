import { expect, test } from "vitest";
import { blockIn } from "../src/blocks.js";

const file = `<template>
  <p title="</p>">{{ total }}</p>
</template>
<script lang="ts">
export const one = 1;
</script>
<script setup lang="ts" generic="T extends Record<string, unknown>">
const total = 2;
</script>
<script></script>
`;

/** Marks where the script starts. */
const placeOf = (script: string, text = file): string | undefined => {
  const block = blockIn(text, script);
  return block && `${block.isFirst} ${block.text.slice(Math.max(0, block.start - 5), block.start)}|${block.text.slice(block.start, block.start + script.length)}`;
};

test("finds each script in the file", () => {
  expect(placeOf("export const one = 1;\n")).toBe('true ts">\n|export const one = 1;\n');
  expect(placeOf("const total = 2;\n")).toMatch(/^false [^|]*>\n\|const total = 2;\n$/);
});

test("knows what is outside of the scripts", () => {
  const block = blockIn(file, "const total = 2;\n")!;
  expect(block.isInScript(file.indexOf("{{"))).toBe(false);
  expect(block.isInScript(file.indexOf("one = 1"))).toBe(true);
});

test("puts a script that is not saved where the one was that is most like it", () => {
  const changed = blockIn(file, "const total = 2;\nconst next = 3;\n")!;
  expect(changed.text).toBe(file.replace("const total = 2;\n", "const total = 2;\nconst next = 3;\n"));
  expect(changed.isFirst).toBe(false);
  expect(blockIn(file, "export const one = 10;\n")!.text).toBe(file.replace("one = 1;", "one = 10;"));
});

test("reads what an Astro file starts with", () => {
  const astro = "---\nconst title = 1;\n---\n<h1>{title}</h1>\n<script>\nlisten();\n</script>\n";
  expect(placeOf("const title = 1;\n", astro)).toBe("true ---\n|const title = 1;\n");
  expect(placeOf("listen();\n", astro)).toMatch(/^false /);
});

test("gives nothing for a file without scripts", () => {
  expect(blockIn("<template></template>", "const a = 1;")).toBeUndefined();
});
