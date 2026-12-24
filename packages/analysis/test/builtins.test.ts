import catalog from "@pure-program/builtins/catalog.json" with { type: "json" };
import { expect, test } from "vitest";

/** Handled by `CONDITIONS`, by looking at the regular expression itself, or not needed. */
const KNOWN = [
  "it has arguments",
  "there is no argument 1",
  "argument 0 is not an object",
  "argument 0 is not an ArrayBuffer or SharedArrayBuffer",
  "the regular expression has no g or y flag",
  "argument 0 is a string",
  "argument 0 is given",
  "argument 0 is not a promise",
  "argument 0 is not a regular expression, or argument 1 is given",
];

test("knows every condition in the catalog", () => {
  const conditions = Object.values(catalog.functions).flatMap((entry) => ("unless" in entry ? entry.unless.map(({ when }) => when) : []));
  expect([...new Set(conditions)].filter((when) => !KNOWN.includes(when))).toEqual([]);
});
