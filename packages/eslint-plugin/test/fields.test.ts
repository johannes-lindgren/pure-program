/** Functions that are kept in a field of a class. They are followed if nothing can put another one there. */
import { describe, expect, test } from "vitest";
import { reasonsFor } from "./required.js";

const add = `class Box { add = (n: number) => n + 1; } const box = new Box();`;
const log = `const log = (n: number) => { console.log(n); return n; };`;

describe("pure", () => {
  test.each([
    `${add} need(() => box.add(1));`,
    `${add} const add = box.add; need(() => add(1));`,
    `${add} const { length } = [1].map(box.add); need(() => length);`,
    `const Box = class { add = (n: number) => n + 1; }; const box = new Box(); need(() => box.add(1));`,
    `const plus = (n: number) => n + 1; class Box { add = plus; } const box = new Box(); need(() => box.add(1));`,
  ])("%s", (code) => expect(reasonsFor(code)).toEqual([]));
});

describe("not pure", () => {
  test.each([
    `class Box { add = (n: number) => { console.log(n); return n; }; } const box = new Box(); need(() => box.add(1));`,
    `class Box { count = 0; add = (n: number) => { this.count++; return n; }; } const box = new Box(); need(() => box.add(1));`,
    `${log} ${add} box.add = log; need(() => box.add(1));`,
    `${log} ${add} const same = box; export const change = () => { same.add = log; }; need(() => box.add(1));`,
    `${log} ${add} box["add"] = log; need(() => box.add(1));`,
    `${log} ${add} Object.assign(box, { add: log }); need(() => box.add(1));`,
    `${log} ${add} const others = { add: log }; Object.assign(box, others); need(() => box.add(1));`,
    `${log} ${add} Object.defineProperty(box, "add", { value: log }); need(() => box.add(1));`,
    `${log} ${add} const name = "add" as "add"; box[name] = log; need(() => box.add(1));`,
    `${log} class Box { add = (n: number) => n + 1; constructor() { this.add = log; } } const box = new Box(); need(() => box.add(1));`,
    `${log} class Box { add: (n: number) => number = (n) => n; constructor(options: object) { Object.assign(this, options); } } const box = new Box({ add: log }); need(() => box.add(1));`,
    `${log} class Box { add = (n: number) => n + 1; } let box = new Box(); box = { add: log }; need(() => box.add(1));`,
    `${log} class Box { constructor(public add: (n: number) => number) {} } const box = new Box(log); need(() => box.add(1));`,
    `${log} class Box { constructor() { return { add: log } as any; } add = (n: number) => n; } const box = new Box(); need(() => box.add(1));`,
    `${log} class Base { add: (n: number) => number = (n) => n; } class Box extends Base { add = log; } const box: Base = new Box(); need(() => box.add(1));`,
    `const make = (run: () => number) => { class Box { add = () => run(); } const box = new Box(); return box; }; need(() => make(Math.random).add());`,
  ])("%s", (code) => expect(reasonsFor(code)).not.toEqual([]));
});
