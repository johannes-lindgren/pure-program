import type { FunctionFacts } from "@pure-program/core";
import ts from "@pure-program/typescript";
import { expect, test } from "vitest";
import { createContext } from "../src/context.js";
import { createHost } from "../src/typescript-host.js";

/** Returns the facts about `subject` in main.ts, with callees given by name. */
const factsAbout = (files: Record<string, string>) => {
  const options: ts.CompilerOptions = { target: ts.ScriptTarget.ES2023, module: ts.ModuleKind.ESNext, strict: true };
  const compilerHost = ts.createCompilerHost(options);
  const { getSourceFile, fileExists } = compilerHost;
  compilerHost.getSourceFile = (name, target) =>
    files[name] !== undefined ? ts.createSourceFile(name, files[name], target, true) : getSourceFile(name, target);
  compilerHost.fileExists = (name) => files[name] !== undefined || fileExists(name);
  compilerHost.getCurrentDirectory = () => "/";

  const program = ts.createProgram(Object.keys(files), options, compilerHost);
  const { host, idOf } = createHost(createContext(program));
  const subject = program
    .getSourceFile("/main.ts")!
    .statements.find((s): s is ts.FunctionDeclaration => ts.isFunctionDeclaration(s) && s.name?.text === "subject")!;

  const facts = host.facts(idOf(subject));
  const factsOf = ({ callees, effects }: FunctionFacts) => ({ callees, effects });
  return { callees: facts.callees.map((id) => factsOf(host.facts(id))), effects: facts.effects };
};

const leaf = { callees: [], effects: [] };

test("follows calls into other files", () => {
  expect(
    factsAbout({
      "/main.ts": `import { double } from "./other"; function subject() { return double(1) + double(2); }`,
      "/other.ts": `export const double = (n: number) => n * 2;`,
    }),
  ).toEqual({ callees: [leaf], effects: [] });
});

test("looks up standard library functions", () => {
  const code = `function subject() { [1].map(String); return Math.random() + new Date().getTime() + new Date(0).getTime(); }`;
  expect(factsAbout({ "/main.ts": code })).toEqual({
    // `map`, `String`, `random`, `getTime`, and `new Date` without and with an argument.
    callees: [[], [], ["random"], [], ["time"], []].map((effects) => ({ callees: [], effects })),
    effects: [],
  });
});

test("reports calls it cannot trace", () => {
  for (const code of [
    `function subject(options: { callback: () => void }) { options.callback(); }`,
    `declare let callback: () => void; function subject() { [1].forEach(callback); }`,
    `function subject(x: any) { x.y(); }`,
    `let f = () => 1; function subject() { f(); }`,
    `function one() { return 1; } let f = one; function subject() { f(); }`,
    `function one() { return 1; } let f = one; function subject() { [1].map(f); }`,
  ]) {
    expect(factsAbout({ "/main.ts": code }), code).toMatchObject({ effects: ["unknown"] });
  }
});

test("does not count calls in a function that is only defined", () => {
  expect(factsAbout({ "/main.ts": `function subject() { return () => Math.random(); }` })).toEqual(leaf);
});

test("assumes that callbacks passed in are pure", () => {
  expect(factsAbout({ "/main.ts": `function subject(callback: () => void) { callback(); }` })).toEqual(leaf);
});

test("counts a function that is passed along as called", () => {
  expect(
    factsAbout({ "/main.ts": `const one = () => 1; function run(f: () => number) { return f(); } function subject() { run(one); }` }),
  ).toEqual({ ...leaf, callees: [leaf, leaf] });
});

test("reports writes to the outside only", () => {
  for (const [body, writesOutside] of [
    ["let n = 0; n += 1; n++; for (n of [1]); [n] = [2];", false],
    ["parameter = 1;", false],
    ["outside = 1;", true],
    ["outside++;", true],
    ["[outside] = [1];", true],
    ["({ outside } = { outside: 1 });", true],
    ["for (outside of [1]);", true],
    ["object.n = 1;", true],
    ["delete object.n;", true],
    ["return () => { outside = 1; };", false],
  ] as const) {
    const code = `let outside = 0; const object: { n?: number } = {}; function subject(parameter: number) { ${body} }`;
    expect(factsAbout({ "/main.ts": code }), body).toMatchObject({ effects: writesOutside ? expect.arrayContaining(["sideEffect"]) : [] });
  }
});
