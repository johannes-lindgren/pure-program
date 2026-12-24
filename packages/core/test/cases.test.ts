import { readFileSync } from "node:fs";
import { setFlagsFromString } from "node:v8";
import { runInNewContext } from "node:vm";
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

test("does not keep the host in memory", () => {
  setFlagsFromString("--expose-gc");
  const collectGarbage: () => void = runInNewContext("gc");
  const analyze = (): void => {
    const host = { facts: (): FunctionFacts => ({ callees: [], effects: [] }), large: new Array(1_000_000).fill(0) };
    expect(createAnalyzer(host).purityOf(1)).toBe("pure");
  };

  const before = process.memoryUsage().heapUsed;
  // Without a pause, WebAssembly itself is not cleaned up.
  for (let index = 0; index < 20; index++) analyze();
  collectGarbage();
  expect((process.memoryUsage().heapUsed - before) / 1e6).toBeLessThan(50);
});
