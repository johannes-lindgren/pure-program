import { expect, test } from "vitest";
import { lint, testIn } from "./ownership.js";

testIn("a function");

// What an earlier run created may not be changed.
test.each([
  `let n = 0; need(() => ++n);`,
  `const list: number[] = []; need(() => list.push(1));`,
  `const list: number[] = []; const add = () => list.push(1); need(() => add());`,
  `const counter = () => { let n = 0; return () => ++n; }; const next = counter(); need(() => next());`,
  `const memo = (f: (o: object) => unknown) => { const known = new WeakMap(); return (o: object) => { known.set(o, f(o)); return known.get(o); }; }; const run = memo(one); need(() => run({}));`,
  `const once = (() => { let done = false; return () => { done = true; return done; }; })(); need(() => once());`,
  `const box = { n: 0, add() { this.n++; } }; need(() => box.add());`,
  `class Box { static n = 0; static add() { Box.n++; } } need(() => Box.add());`,
  `class Box { static n = 0; static add() { this.n++; } } need(() => Box.add());`,
  `const make2 = () => { const a = make(); return { get: () => a }; }; const kept = make2(); need(() => { kept.get().name = "b"; });`,
  `const f = (list: Item[]) => () => list; const g = f(items); need(() => g().push(outside));`,
])("does not let a later call change what an earlier run created: %s", (code) => {
  expect(lint(code)).not.toEqual([]);
});
