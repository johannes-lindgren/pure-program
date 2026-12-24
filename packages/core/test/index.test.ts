import { expect, test } from "vitest";
import { createAnalyzer, type FunctionFacts } from "../src/index.js";

test("asks the host about each function once", () => {
  const facts: FunctionFacts[] = [
    { callees: [1, 0], effects: [] },
    { callees: [], effects: [] },
  ];
  const asked: number[] = [];
  const analyzer = createAnalyzer({
    facts: (id) => {
      asked.push(id);
      return facts[id]!;
    },
  });

  expect(analyzer.purityOf(0)).toBe("pure");
  analyzer.purityOf(1);

  expect(asked).toEqual([0, 1]);
  expect(analyzer.analyzedCount).toBe(2);
});

test("passes on an error thrown by the host", () => {
  const analyzer = createAnalyzer({
    facts: () => {
      throw new Error("lost the program");
    },
  });
  expect(() => analyzer.purityOf(0)).toThrow("lost the program");
});
