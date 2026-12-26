/** Facts in a `.pts` file are JSON5, and a mistake must not make something disappear. */
import { expect, test } from "vitest";
import { createReader } from "../src/facts.js";

const read = (text: string): unknown => createReader(text, "file.pts").object();

test("reads JSON5", () => {
  expect(read(`{ /* why */ 'effects': ["a", 'b',], "throws": true, new: null, x: [-1, +2, .5, 0x10, 1e3], } // end`)).toEqual({ effects: ["a", "b"], throws: true, new: null, x: [-1, 2, 0.5, 16, 1000] });
  const facts = read("{ __proto__: { throws: false } }") as object;
  expect(Object.keys(facts)).toEqual(["__proto__"]);
  expect(Object.getPrototypeOf(facts)).toBe(Object.prototype);
});

test.each([
  [`{ effects: [], effects: ["network"] }`, `"effects" is there twice`],
  [`{ effects: [network] }`, `A text needs quotes: "network"`],
  [`{ effects: ["a" "b"] }`, ", was expected"],
  [`{ effects: [,] }`, "A value was expected"],
  ["{ effects: [`a`] }", "A value was expected"],
  [`{ effects: [...others] }`, "A value was expected"],
  [`{ x: 1_000 }`, "is not a number in JSON5"],
  [`{ x: 010 }`, "Octal literals"],
  [`{ effects: ["a] }`, "Unterminated string"],
  [`{ effects: [] /* `, "expected"],
  ["", "but this is the end of the file"],
])("reports %s", (text, message) => expect(() => read(text)).toThrow(message));

test("reports another character, and where it is", () => {
  expect(() => createReader("\r\n\r\n  ⊧ {}", "file.pts").take("⊨")).toThrow("file.pts:3:3: This is ⊧ (U+22A7), which only looks like ⊨ (U+22A8)");
  expect(() => createReader("⊢ {}", "file.pts").take("⊨")).toThrow("U+22A2");
});
