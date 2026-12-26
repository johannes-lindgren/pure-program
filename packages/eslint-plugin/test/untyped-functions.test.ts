import { expect, test } from "vitest";
import { reasonsFor } from "./required.js";

/** Functions in lists and objects, where their type does not tell that they are functions. */
const setup = `
const make = (n: number): any => () => Date.now();
const either = (n: number): any => { return n > 1 ? () => Date.now() : () => 1 };
const quiet = (): any => () => 1;
const run = (list: any[]): any => { list.forEach((each: any) => each()); };
const direct = (cb: any): any => { [cb, quiet()].forEach((each: any) => each()); };
const ok = () => {};
const pick = (one: any, other: any): any => one;
const id = <T,>(x: T): T => x;
const both = <T,>(x: T) => { [x, ok].forEach((each: any) => each()); };
`;

const cases = {
  reported: {
    "[make(1), ok].forEach((each: any) => each())": "() => { [make(1), ok].forEach((each: any) => each()); }",
    "[either(1), ok].forEach((each: any) => each())": "() => { [either(1), ok].forEach((each: any) => each()); }",
    "[c ? make(1) : ok, ok].forEach((each: any) => each())": "(c: boolean) => { [c ? make(1) : ok, ok].forEach((each: any) => each()); }",
    "[c ? make(1) : quiet(), ok].forEach((each: any) => each())": "(c: boolean) => { [c ? make(1) : quiet(), ok].forEach((each: any) => each()); }",
    "const f = make(1); [f, ok].forEach((each: any) => each())": "() => { const f = make(1); [f, ok].forEach((each: any) => each()); }",
    "const f: any = () => Date.now(); [f, ok].forEach((each: any) => each())": "() => { const f: any = () => Date.now(); [f, ok].forEach((each: any) => each()); }",
    "const o = { f: make(1), g: ok }; Object.values(o).forEach((each: any) => each())": "() => { const o = { f: make(1), g: ok }; Object.values(o).forEach((each: any) => each()); }",
    "run([make(1), ok])": "() => { run([make(1), ok]); }",
    "direct(make(1))": "() => { direct(make(1)); }",
    "direct(() => Date.now())": "() => { direct(() => Date.now()); }",
    "const list = [ok, make(1)]; for (const each of list) (each as any)()": "() => { const list = [ok, make(1)]; for (const each of list) (each as any)(); }",
    "const [f] = [make(1), ok]; f()": "() => { const [f] = [make(1), ok]; f(); }",
    "const { f } = { f: make(1), g: ok }; f()": "() => { const { f } = { f: make(1), g: ok }; f(); }",
    "const o = { f: make(1), g: ok }; o.f()": "() => { const o = { f: make(1), g: ok }; o.f(); }",
    "[ok].concat(make(1)).forEach((each: any) => each())": "() => { [ok].concat(make(1)).forEach((each: any) => each()); }",
    "[pick(make(1), ok), ok].forEach((each: any) => each())": "() => { [pick(make(1), ok), ok].forEach((each: any) => each()); }",
    "[make(1) || ok, ok].forEach((each: any) => each())": "() => { [make(1) || ok, ok].forEach((each: any) => each()); }",
    "[...[make(1)], ok].forEach((each: any) => each())": "() => { [...[make(1)], ok].forEach((each: any) => each()); }",
    "[ok, ok].map(() => make(1)).forEach((each: any) => each())": "() => { [ok, ok].map(() => make(1)).forEach((each: any) => each()); }",
    "[[make(1)], [ok]].forEach((each: any) => each[0]())": "() => { [[make(1)], [ok]].forEach((each: any) => each[0]()); }",
    "const m = new Map([[\"a\", make(1)], [\"b\", ok]]); m.get(\"a\")()": "() => { const m = new Map([[\"a\", make(1)], [\"b\", ok]]); m.get(\"a\")(); }",
    "[ok, (make(1))].find(Boolean)!()": "() => { [ok, (make(1))].find(Boolean)!(); }",
    "[make(1), ok].at(0)()": "() => { [make(1), ok].at(0)(); }",
    "[make(1), ok][0]()": "() => { [make(1), ok][0](); }",
    "const f: unknown = () => Date.now(); [f, ok].forEach((each: any) => each())": "() => { const f: unknown = () => Date.now(); [f, ok].forEach((each: any) => each()); }",
    "const f: object = () => Date.now(); [f, ok].forEach((each: any) => each())": "() => { const f: object = () => Date.now(); [f, ok].forEach((each: any) => each()); }",
    "const f: {} = () => Date.now(); [f, ok].forEach((each: any) => each())": "() => { const f: {} = () => Date.now(); [f, ok].forEach((each: any) => each()); }",
    "const f: Function = () => Date.now(); [f, ok].forEach((each: any) => each())": "() => { const f: Function = () => Date.now(); [f, ok].forEach((each: any) => each()); }",
    "const f: { length: number } = () => Date.now(); [f, ok].forEach((each: any) => each())": "() => { const f: { length: number } = () => Date.now(); [f, ok].forEach((each: any) => each()); }",
    "const f: {} = () => Date.now(); (f as any)()": "() => { const f: {} = () => Date.now(); (f as any)(); }",
    "const f: { length: number } = () => Date.now(); (f as any)()": "() => { const f: { length: number } = () => Date.now(); (f as any)(); }",
    "direct((() => Date.now()) as {})": "() => { direct((() => Date.now()) as {}); }",
    "const f: { length: number } = () => Date.now(); direct(f)": "() => { const f: { length: number } = () => Date.now(); direct(f); }",
    "const f: { length: number } = () => Date.now(); run([f])": "() => { const f: { length: number } = () => Date.now(); run([f]); }",
    "both(() => Date.now())": "() => { both(() => Date.now()); }",
    "const f: { length: number } = () => Date.now(); both(f)": "() => { const f: { length: number } = () => Date.now(); both(f); }",
    "[id(() => Date.now()), ok].forEach((each: any) => each())": "() => { [id(() => Date.now()), ok].forEach((each: any) => each()); }",
    "const o: { a: { length: number } } = { a: () => Date.now() }; Object.values(o).forEach((each: any) => each())": "() => { const o: { a: { length: number } } = { a: () => Date.now() }; Object.values(o).forEach((each: any) => each()); }",
    "const o: { a: { length: number } } = { a: () => Date.now() }; (o.a as any)()": "() => { const o: { a: { length: number } } = { a: () => Date.now() }; (o.a as any)(); }",
    "const f: { length: number } = () => Date.now(); [1].map(f as any)": "() => { const f: { length: number } = () => Date.now(); [1].map(f as any); }",
    "const f: { length: number } | string = () => Date.now(); [f, ok].forEach((each: any) => each())": "() => { const f: { length: number } | string = () => Date.now(); [f, ok].forEach((each: any) => each()); }",
    "const h = (): { length: number } => () => Date.now(); both(h())": "() => { const h = (): { length: number } => () => Date.now(); both(h()); }",
    "class A { constructor(public f: unknown) {} go() { both(this.f); } } new A(() => Date.now()).go()": "() => { class A { constructor(public f: unknown) {} go() { both(this.f); } } new A(() => Date.now()).go(); }",
    "const l: unknown[] = []; l.push(() => Date.now()); l.forEach((e: any) => e())": "() => { const l: unknown[] = []; l.push(() => Date.now()); l.forEach((e: any) => e()); }",
    "const o: Record<string, { length: number }> = {}; o.a = () => Date.now(); (o.a as any)()": "() => { const o: Record<string, { length: number }> = {}; o.a = () => Date.now(); (o.a as any)(); }",
    "const g: object = [() => Date.now()]; (g as any).forEach((e: any) => e())": "() => { const g: object = [() => Date.now()]; (g as any).forEach((e: any) => e()); }",
    "const g: {} = { a: () => Date.now() }; Object.values(g).forEach((e: any) => e())": "() => { const g: {} = { a: () => Date.now() }; Object.values(g).forEach((e: any) => e()); }",
    "const g: {} = { a: () => Date.now() }; const call = (x: any) => x.a(); call(g)": "() => { const g: {} = { a: () => Date.now() }; const call = (x: any) => x.a(); call(g); }",
    "const g: {} = { a: { b: () => Date.now() } }; const call = (x: any) => x.a.b(); call(g)": "() => { const g: {} = { a: { b: () => Date.now() } }; const call = (x: any) => x.a.b(); call(g); }",
    "const g: Object = { a: () => Date.now() }; const call = (x: any) => x.a(); call(g)": "() => { const g: Object = { a: () => Date.now() }; const call = (x: any) => x.a(); call(g); }",
    "const g: {} = [() => Date.now()]; run(g as any)": "() => { const g: {} = [() => Date.now()]; run(g as any); }",
  },
  fine: {
    "[quiet(), ok].forEach((each: any) => each())": "() => { [quiet(), ok].forEach((each: any) => each()); }",
    "direct(quiet())": "() => { direct(quiet()); }",
    "[ok, () => 1].forEach((each: any) => each())": "() => { [ok, () => 1].forEach((each: any) => each()); }",
    "const f: unknown = () => 1; [f, ok].forEach((each: any) => each())": "() => { const f: unknown = () => 1; [f, ok].forEach((each: any) => each()); }",
    "const g: {} = { a: () => 1 }; const call = (x: any) => x.a(); call(g)": "() => { const g: {} = { a: () => 1 }; const call = (x: any) => x.a(); call(g); }",
    "const g: {} = {}; both(ok); [g].map(String)": "() => { const g: {} = {}; both(ok); [g].map(String); }",
    "const g: { length: number } = [1]; Math.max(g.length)": "() => { const g: { length: number } = [1]; Math.max(g.length); }",
  },
};

const reasons = (code: string): string[] => reasonsFor(`${setup}/** @pure */ export const f = ${code};`);

test.each(Object.entries(cases.reported))("reported: %s", (_, code) => expect(reasons(code)).not.toEqual([]));
test.each(Object.entries(cases.fine))("fine: %s", (_, code) => expect(reasons(code)).toEqual([]));
