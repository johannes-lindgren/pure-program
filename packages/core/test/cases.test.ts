import { readFileSync } from "node:fs";
import { expect, test } from "vitest";
import { createAnalyzer, type Effect, type FunctionFacts } from "../src/index.js";

interface Case {
  name: string;
  functions: Record<string, FunctionFacts>;
  function: number;
  expected: { analyzed: number[]; effects: Effect[]; explanations: Partial<Record<Effect, number[]>> };
}

// JSON, so that a core written in another language can run the same cases.
const cases: Case[] = JSON.parse(readFileSync(new URL("cases.json", import.meta.url), "utf8"));

test.each(cases)("$name", ({ functions, function: id, expected }) => {
  const asked: number[] = [];
  const analyzer = createAnalyzer({
    facts: (id) => {
      asked.push(id);
      return functions[id]!;
    },
  });

  expect(analyzer.effectsOf(id)).toEqual(expected.effects);
  for (const effect of ["sideEffect", "unknown", "readsReactive", "readsMutable", "throws"] as const) {
    expect(Array.from(analyzer.explain(id, effect)), effect).toEqual(expected.explanations[effect] ?? []);
  }
  expect(asked.toSorted((a, b) => a - b)).toEqual(expected.analyzed);
});
