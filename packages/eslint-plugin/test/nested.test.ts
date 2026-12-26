/** What the settings say about functions of functions, at any depth. Mostly attempts to get impure code through. */
import { RuleTester } from "@typescript-eslint/rule-tester";
import { afterAll, describe, it } from "vitest";
import { browser } from "@pure-program/presets";
import plugin from "../src/index.js";
import { fullFunctions } from "./full.js";

RuleTester.afterAll = afterAll;
RuleTester.describe = describe;
RuleTester.it = it;

const languageOptions = { parserOptions: { project: "./tsconfig.cases.json", tsconfigRootDir: import.meta.dirname } };
const settings = (functions: object) => ({ "pure-program": { effects: { platform: browser, packages: { nested: { import: { effects: [] }, functions: fullFunctions({ known: { effects: ["lock"], optional: true }, ...functions }) } } } } });
const names = "withLock, open, connect, pair, wait, deep, setup, start, same, curry, produce, each, transaction, watch";
const selector = "VariableDeclarator[id.name='main'] > ArrowFunctionExpression";

/** The code of `main`, which may only have the effect `lock`, and what goes before it. */
const inMain = (name: string, code: string, functions: object, { before = "", errors = 0 }: { before?: string; errors?: number | object[] } = {}) => ({
  name,
  code: `import { ${names} } from "nested"; const log = () => console.log(1); ${before} export const main = async (given: () => void) => { ${code} };`,
  options: [{ selector, allow: ["lock"] }],
  settings: settings(functions),
  ...(errors !== 0 && { errors }),
});
const passes = (name: string, code: string, functions: object, before = "") => inMain(name, code, functions, { before });
const fails = (name: string, code: string, functions: object, before = "") => inMain(name, code, functions, { before, errors: 1 });

/** The same, if it is not clear what one function does and another one has the effect. */
const failsTwice = (name: string, code: string, functions: object, before = "") => inMain(name, code, functions, { before, errors: 2 });

const now = { runs: "now" };
const later = { runs: "later" };
const pure = { effects: [] };
const lock = { effects: ["lock"] };
const loud = { effects: ["log"] };
/** `withLock` passes this to what it gets. */
const gives = (release: unknown, others = {}) => ({ withLock: { effects: [], params: { 0: { runs: "now", params: { 0: release }, ...others } } } });
const opens = (api: unknown) => ({ open: { effects: [], params: { 0: { runs: "now", params: { 0: api } } } } });
const nothing = { withLock: pure };

new RuleTester({ languageOptions, settings: { "pure-program": { effects: { platform: browser } } } }).run("what a callback gets", plugin.rules["allowed-effects"], {
  valid: [
    passes("an effect that is allowed", `withLock((release) => release());`, gives(lock)),
    passes("a pure function", `withLock((release) => { release(); });`, gives(pure)),
    passes("one that is not called", `withLock((release) => {});`, gives(loud)),
    passes("not described, and not called", `withLock((release) => 1);`, nothing),
    passes("by name", `withLock(run);`, gives(lock), `const run = (release: () => void) => release();`),
    passes("by name, in this function", `const run = (release: () => void) => release(); withLock(run);`, gives(lock)),
    passes("a function declaration", `withLock(run);`, gives(lock), `function run(release: () => void) { release(); }`),
    passes("passed on by a function around it", `const wrap = (work: (release: () => void) => void) => withLock(work); wrap((release) => release());`, gives(lock)),
    passes("in a function in the callback", `withLock((release) => { const stop = () => release(); stop(); });`, gives(lock)),
    passes("through another function", `withLock((release) => call(release));`, gives(lock), `const call = (f: () => void) => f();`),
    passes("by name, through another function", `withLock(run);`, gives(lock), `const call = (f: () => void) => f(); const run = (release: () => void) => call(release);`),
    passes("later", `withLock((release) => release());`, { withLock: { effects: [], params: { 0: { runs: "later", params: { 0: loud } } } } }),
    passes("in an object", `open((api) => api.release());`, opens({ inside: { release: lock, close: loud } })),
    passes("destructured", `open(({ release }) => release());`, opens({ inside: { release: lock, close: loud } })),
    passes("destructured, under another name", `open(({ release: stop }) => stop());`, opens({ inside: { release: lock, close: loud } })),
    passes("destructured later", `open((api) => { const { release } = api; release(); });`, opens({ inside: { release: lock, close: loud } })),
    passes("all others", `open((api) => api.close());`, opens({ inside: { release: loud, "*": lock } })),
    passes("an object that is passed on", `open((api) => call(api));`, opens({ inside: { release: lock, "*": lock } }), `const call = (api: { release: () => void }) => api.release();`),
    passes("an object by name", `open(run);`, opens({ inside: { release: lock } }), `const run = (api: { release: () => void }) => api.release();`),
    passes("an argument", `withLock((other) => other(), () => {});`, gives({ param: 1 })),
    passes("an argument by name", `withLock(run, () => {});`, gives({ param: 1 }), `const run = (other: () => void) => other();`),
    passes("three levels", `deep((second) => second((fourth) => fourth()));`, { deep: { effects: [], params: { 0: { runs: "now", params: { 0: { effects: [], params: { 0: { runs: "now", params: { 0: lock } } } } } } } } }),
    passes("three levels by name", `deep(first);`, { deep: { effects: [], params: { 0: { runs: "now", params: { 0: { effects: [], params: { 0: { runs: "now", params: { 0: lock } } } } } } } } }, `const third = (fourth: () => void) => fourth(); const first = (second: (third: (fourth: () => void) => void) => void) => second(third);`),
    passes("later, on the second level", `deep((second) => second((fourth) => log()));`, { deep: { effects: [], params: { 0: { runs: "now", params: { 0: { effects: [], params: { 0: later } } } } } } }),
    passes("an item of a list that was passed", `each([() => {}], (item) => item());`, { each: { effects: [], params: { 1: now }, passesOnInside: [0] } }),
  ],
  invalid: [
    fails("another effect", `withLock((release) => release());`, gives(loud)),
    fails("not described", `withLock((release) => release());`, nothing),
    fails("not described, for one that is known to run", `withLock((release) => release());`, { withLock: { effects: [], params: { 0: now } } }),
    fails("only new", `withLock((release) => release());`, gives("new")),
    fails("only primitive", `withLock((release) => release());`, gives("primitive")),
    fails("all positions", `withLock((release) => release());`, { withLock: { effects: [], params: { "*": { runs: "now", params: { "*": loud } } } } }),
    fails("by name", `withLock(run);`, gives(loud), `const run = (release: () => void) => release();`),
    fails("by name, not described", `withLock(run);`, nothing, `const run = (release: () => void) => release();`),
    fails("by name, of any type", `withLock(run);`, nothing, `const run = (release: any) => release();`),
    fails("a function declaration", `withLock(run);`, gives(loud), `function run(release: () => void) { release(); }`),
    fails("a method", `withLock(new Box().run);`, gives(loud), `class Box { run(release: () => void) { release(); } }`),
    fails("one of two", `withLock(given ? (release) => {} : (release) => release());`, gives(loud)),
    fails("one of two, by name", `withLock(given ? one : two);`, gives(loud), `const one = (release: () => void) => {}; const two = (release: () => void) => release();`),
    fails("in brackets", `withLock(((release) => release()) as (release: () => void) => void);`, gives(loud)),
    fails("a function expression with a name", `withLock(function run(release) { release(); });`, gives(loud)),
    fails("one that calls itself with another function", `let isDone = false; withLock(function run(release) { release(); if (!isDone) { isDone = true; run(log); } });`, gives(pure)),
    fails("passed on by a function around it", `const wrap = (work: (release: () => void) => void) => withLock(work); wrap((release) => release());`, gives(loud)),
    fails("passed on by a function around it, not described", `const wrap = (work: (release: () => void) => void) => withLock(work); wrap((release) => release());`, nothing),
    fails("passed on by a function around it, of any type", `const wrap = (work: any) => withLock(work); wrap((release: () => void) => release());`, nothing),
    fails("in a function in the callback", `withLock((release) => { const stop = () => release(); stop(); });`, gives(loud)),
    fails("by name, in a function in the callback", `withLock(run);`, gives(loud), `const run = (release: () => void) => { const stop = () => release(); stop(); };`),
    fails("by name, in a callback of the callback", `withLock(run);`, gives(loud), `const run = (release: () => void) => { [1].forEach(() => release()); };`),
    fails("by name, as a callback of the callback", `withLock(run);`, gives(loud), `const run = (release: () => void) => { [1].forEach(release); };`),
    fails("through another function", `withLock((release) => call(release));`, gives(loud), `const call = (f: () => void) => f();`),
    fails("by name, through another function", `withLock(run);`, gives(loud), `const call = (f: () => void) => f(); const run = (release: () => void) => call(release);`),
    fails("by name, through an object", `withLock(run);`, gives(loud), `const call = (all: { f: () => void }) => all.f(); const run = (release: () => void) => call({ f: release });`),
    fails("by name, through a variable", `withLock(run);`, gives(loud), `const run = (release: () => void) => { const stop = release; stop(); };`),
    fails("by name, through bind", `withLock(run);`, gives(loud), `const run = (release: () => void) => { release.bind(null)(); };`),
    fails("through call", `withLock((release) => release.call(null));`, gives(loud)),
    fails("all arguments", `withLock((...all) => all[0]());`, gives(loud)),
    fails("all arguments by name", `withLock(run);`, gives(loud), `const run = (...all: (() => void)[]) => all[0]!();`),
    fails("with arguments", `withLock(run);`, gives(loud), `function run() { arguments[0](); }`),
    fails("a default", `withLock((release = log) => release());`, gives(pure)),
    fails("a default by name", `withLock(run);`, gives(pure), `const run = (release = log) => release();`),
    fails("replaced", `withLock((release) => { release = log; release(); });`, gives(pure)),
    fails("replaced by name", `withLock(run);`, gives(pure), `const run = (release: () => void) => { release = log; release(); };`),
    fails("spread", `withLock(...([run] as const));`, gives(loud), `const run = (release: () => void) => release();`),
    fails("in an object", `open((api) => api.close());`, opens({ inside: { release: lock, close: loud } })),
    fails("in an object, not described", `open((api) => api.close());`, opens({ inside: { release: lock } })),
    fails("in an object, of which nothing is described", `open((api) => api.close());`, { open: pure }),
    fails("in an object, under a name that is not known", `open((api) => api[key]());`, opens({ inside: { release: lock, close: loud } }), `declare const key: "release" | "close";`),
    fails("destructured", `open(({ close }) => close());`, opens({ inside: { release: lock, close: loud } })),
    fails("destructured, under another name", `open(({ close: release }) => release());`, opens({ inside: { release: lock, close: loud } })),
    fails("destructured, all others", `open(({ release, ...others }) => others.close());`, opens({ inside: { release: lock, close: loud } })),
    fails("destructured by name", `open(run);`, opens({ inside: { release: loud } }), `const run = ({ release }: { release: () => void }) => release();`),
    fails("destructured with a default", `open(({ release = log }) => release());`, opens({ inside: { release: pure } })),
    fails("an object by name", `open(run);`, opens({ inside: { release: loud } }), `const run = (api: { release: () => void }) => api.release();`),
    fails("an object by name, not described", `open(run);`, { open: pure }, `const run = (api: { release: () => void }) => api.release();`),
    fails("an object that is passed on", `open((api) => call(api));`, opens({ inside: { release: loud, "*": pure } }), `const call = (api: { release: () => void }) => api.release();`),
    fails("an object that is passed on, of which not all is described", `open((api) => call(api));`, opens({ inside: { release: lock } }), `const call = (api: { release: () => void }) => api.release();`),
    fails("an object that is passed on and changed before", `open((api) => { api.release = log; call(api); });`, opens({ new: true, inside: { release: pure, "*": pure } }), `const call = (api: { release: () => void }) => api.release();`),
    fails("an object that another function changes", `open((api) => { spoil(api); api.release(); });`, opens({ new: true, inside: { release: pure, "*": pure } }), `const spoil = (api: { release: () => void }) => { api.release = log; };`),
    fails("a property that is replaced", `open((api) => { api.release = log; api.release(); });`, opens({ new: true, inside: { release: pure } })),
    fails("an argument", `withLock((other) => other(), log);`, gives({ param: 1 })),
    fails("an argument by name", `withLock(run, log);`, gives({ param: 1 }), `const run = (other: () => void) => other();`),
    fails("an argument that it keeps", `withLock((release) => release(), log);`, gives({ effects: [], keeps: [1] })),
    fails("a function that throws", `withLock((release) => release());`, gives({ effects: ["throws"] })),
    fails("a callback for what it gets", `open((api) => api.on(log));`, opens({ inside: { on: { effects: [], params: { 0: now } } } })),
    fails("a callback for what it gets, by name", `open(run);`, opens({ inside: { on: { effects: [], params: { 0: now } } } }), `const run = (api: { on: (f: () => void) => void }) => api.on(log);`),
    fails("three levels", `deep((second) => second((fourth) => fourth()));`, { deep: { effects: [], params: { 0: { runs: "now", params: { 0: { effects: [], params: { 0: { runs: "now", params: { 0: loud } } } } } } } } }),
    fails("three levels, not described", `deep((second) => second((fourth) => fourth()));`, { deep: { effects: [], params: { 0: { runs: "now", params: { 0: pure } } } } }),
    fails("three levels by name", `deep(first);`, { deep: { effects: [], params: { 0: { runs: "now", params: { 0: { effects: [], params: { 0: { runs: "now", params: { 0: loud } } } } } } } } }, `const third = (fourth: () => void) => fourth(); const first = (second: (third: (fourth: () => void) => void) => void) => second(third);`),
    fails("on the second level", `deep((second) => second(() => log()));`, { deep: { effects: [], params: { 0: { runs: "now", params: { 0: { effects: [], params: { 0: now } } } } } } }),
    fails("an item of a list that was passed", `each([log], (item) => item());`, { each: { effects: [], params: { 1: now }, passesOnInside: [0] } }),
    fails("a function that passes itself on", `withLock(run);`, gives(loud), `const run = (release: () => void): void => { release(); withLock(run); };`),
  ],
} as never);

const setup = (returns: object) => ({ setup: { effects: [], params: { 0: { runs: "now", returns } } } });
const start = (inside: object, runs = "later") => ({ start: { effects: [], params: { 0: { runs, inside } } } });

new RuleTester({ languageOptions, settings: { "pure-program": { effects: { platform: browser } } } }).run("what a callback returns, and objects of callbacks", plugin.rules["allowed-effects"], {
  valid: [
    passes("later", `setup(() => log);`, setup(later)),
    passes("nothing", `setup(() => {});`, setup(now)),
    passes("a pure function", `setup(() => () => {});`, setup(now)),
    passes("what it gets", `setup(() => (release: () => void) => release());`, setup({ runs: "now", params: { 0: lock } })),
    passes("one by name, others not", `start({ ready: () => {}, done: log });`, start({ ready: now, done: later })),
    passes("what one gets", `start({ done: (stop) => stop() });`, start({ done: { runs: "now", params: { 0: lock } } })),
    passes("a method", `start({ done(stop) { stop(); } });`, start({ done: { runs: "now", params: { 0: lock } } })),
    passes("deeper inside", `start({ steps: { first: log } });`, start({ steps: { runs: "later", inside: { first: later } } })),
  ],
  invalid: [
    fails("now", `setup(() => log);`, setup(now)),
    fails("now, a new function", `setup(() => () => log());`, setup(now)),
    fails("now, by name", `setup(create);`, setup(now), `const create = () => { return () => log(); };`),
    fails("now, passed on by a function around it", `const wrap = (create: () => () => void) => setup(create); wrap(() => log);`, setup(now)),
    failsTwice("what it gets", `setup(() => (release: any) => release());`, setup({ runs: "now", params: { 0: loud } })),
    fails("what it gets, by name", `setup(() => run);`, setup({ runs: "now", params: { 0: loud } }), `const run: any = (release: () => void) => release();`),
    fails("one by name", `start({ ready: log, done: () => {} });`, start({ ready: now, done: later })),
    fails("one that is not described", `start({ done: log });`, start({ ready: later })),
    fails("a name that is not known", `start({ [key]: log });`, start({ ready: now, done: later }), `declare const key: "ready" | "done";`),
    fails("spread", `start({ ...all });`, start({ ready: now, done: later }), `const all = { ready: log };`),
    fails("a variable", `start(all);`, start({ ready: now, done: later }), `const all = { ready: log };`),
    failsTwice("a getter", `start({ get ready() { log(); return () => {}; } });`, start({ ready: now })),
    fails("a method", `start({ ready() { log(); } });`, start({ ready: now })),
    fails("what one gets", `start({ done: (stop) => stop() });`, start({ done: { runs: "now", params: { 0: loud } } })),
    fails("what one gets, not described", `start({ done: (stop) => stop() });`, start({ done: now })),
    fails("what one gets, by name", `start({ done });`, start({ done: { runs: "now", params: { 0: loud } } }), `const done = (stop: () => void) => stop();`),
    fails("what one gets, from a variable", `start(all);`, start({ done: { runs: "now", params: { 0: loud } } }), `const all = { done: (stop: () => void) => stop() };`),
    fails("deeper inside", `start({ steps: { first: log } });`, start({ steps: { runs: "later", inside: { first: now } } })),
    fails("deeper inside, not described", `start({ steps: { first: log } });`, start({ steps: now })),
    fails("nothing described", `start({ ready: log });`, { start: pure }),
  ],
} as never);

const returns = (value: unknown, params: object = { "*": later }) => ({ effects: [], params, returns: value });

new RuleTester({ languageOptions, settings: { "pure-program": { effects: { platform: browser } } } }).run("what a function returns", plugin.rules["allowed-effects"], {
  valid: [
    passes("a property", `connect().release();`, { connect: returns({ inside: { release: lock, close: loud } }) }),
    passes("a property of a variable", `const api = connect(); api.release();`, { connect: returns({ inside: { release: lock } }) }),
    passes("destructured", `const { release } = connect(); release();`, { connect: returns({ inside: { release: lock } }) }),
    passes("a list", `const [, stop] = pair(); stop();`, { pair: returns({ inside: { 1: lock } }) }),
    passes("deeper inside", `const { parts: { stop } } = connect(); stop();`, { connect: returns({ inside: { parts: { inside: { stop: lock } } } }) }),
    passes("a promise", `const { release } = await wait(); release();`, { wait: returns({ inside: { release: lock } }) }),
    passes("an argument", `same(() => {})();`, { same: returns({ param: 0 }) }),
    passes("an argument with an effect", `const f = same(run); f();`, { same: returns({ param: 0 }) , connect: lock }, `const run = () => { connect(); };`),
    passes("a property of an argument", `same(connect()).release();`, { same: returns({ param: 0 }), connect: returns({ inside: { release: lock } }) }),
    passes("one that returns another", `curry(() => {})(() => {})();`, { curry: returns({ effects: [], params: { 0: later }, returns: { effects: ["lock"] } }) }),
    passes("something new, to change", `const api = connect(); api.items.name = "a";`, { connect: returns({ inside: { items: "new" } }) }),
    passes("something new for a callback, to change", `produce({ name: "", tags: [] }, (draft) => { draft.name = "a"; });`, { produce: { effects: [], params: { 1: { runs: "now", params: { 0: "new" } } } } }),
    passes("an own object for a callback, to change", `const item = { name: "", tags: [] }; produce(item, (draft) => { draft.name = "a"; });`, { produce: { effects: [], params: { 1: { runs: "now", params: { 0: { param: 0 } } } } } }),
  ],
  invalid: [
    fails("a property", `connect().close();`, { connect: returns({ inside: { release: lock, close: loud } }) }),
    fails("a property that is not described", `connect().close();`, { connect: returns({ inside: { release: lock } }) }),
    fails("a property of a variable", `const api = connect(); api.release();`, { connect: returns({ inside: { release: loud } }) }),
    fails("a property that is replaced", `const api = connect(); api.release = log; api.release();`, { connect: returns({ new: true, inside: { release: pure } }) }),
    fails("a property that is replaced and destructured", `const api = connect(); api.release = log; const { release } = api; release();`, { connect: returns({ new: true, inside: { release: pure } }) }),
    fails("a property that is replaced with others", `const api = connect(); Object.assign(api, { release: log }); api.release();`, { connect: returns({ new: true, inside: { release: pure } }) }),
    fails("a variable that is replaced", `let api = connect(); api = { ...api, release: log }; api.release();`, { connect: returns({ inside: { release: pure } }) }),
    fails("destructured with a default", `const { release = log } = connect(); release();`, { connect: returns({ inside: { release: pure } }) }),
    fails("destructured and replaced", `let { release } = connect(); release = log; release();`, { connect: returns({ inside: { release: pure } }) }),
    fails("a list", `const [, stop] = pair(); stop();`, { pair: returns({ inside: { 1: loud } }) }),
    fails("deeper inside", `const { parts: { stop } } = connect(); stop();`, { connect: returns({ inside: { parts: { inside: { stop: loud } } } }) }),
    fails("a promise", `const { release } = await wait(); release();`, { wait: returns({ inside: { release: loud } }) }),
    fails("what is not described, for a callback that returns a pure function", `withLock(() => () => {})();`, nothing),
    fails("what is not described, for a callback that returns what it gets", `withLock((release) => release)();`, gives(lock)),
    failsTwice("what a callback returns", `withLock(() => log)();`, nothing),
    failsTwice("what a callback returns, by name", `withLock(run)();`, nothing, `const run = () => () => log();`),
    failsTwice("what a callback gets and returns", `withLock((release) => release)();`, gives(loud)),
    fails("what a callback gets and returns, not described", `withLock((release) => release)();`, nothing),
    fails("what a callback returns, passed on by a function around it", `const wrap = (work: () => () => void) => withLock(work); wrap(() => log)();`, nothing),
    fails("one of two", `const api = given ? connect() : { release: log }; api.release();`, { connect: returns({ inside: { release: pure } }) }),
    fails("an argument", `same(log)();`, { same: returns({ param: 0 }) }),
    fails("an argument in a variable", `const f = same(() => log()); f();`, { same: returns({ param: 0 }) }),
    fails("an argument that is not clear", `same(...([log] as const))();`, { same: returns({ param: 0 }) }),
    fails("an argument through call", `same.call(null, log)();`, { same: returns({ param: 0 }) }),
    fails("another argument that does not exist", `same(() => {})();`, { same: returns({ param: 1 }) }),
    fails("a property of an argument", `same(connect()).release();`, { same: returns({ param: 0 }), connect: returns({ inside: { release: loud } }) }),
    fails("one that returns another", `curry(() => {})(() => {})();`, { curry: returns({ effects: [], params: { 0: later }, returns: loud }) }),
    fails("one that calls its argument", `curry(() => {})(log);`, { curry: returns({ effects: [], params: { 0: now } }) }),
    fails("one that calls the first argument", `curry(log)(() => {});`, { curry: returns({ effects: [], params: { 0: later }, keeps: [0] }) }),
    fails("one that returns the argument of its own", `curry(() => {})(log)();`, { curry: returns({ effects: [], params: { 0: later }, returns: { param: 0 } }) }),
    fails("something that is not said to be new", `const api = connect(); api.items.name = "a";`, { connect: returns({ inside: { release: lock } }) }),
    fails("something new from outside", `api.items.name = "a";`, { connect: returns({ inside: { items: "new" } }) }, `const api = connect();`),
    fails("not said to be new for a callback", `produce({ name: "", tags: [] }, (draft) => { draft.name = "a"; });`, { produce: { effects: [], params: { 1: now } } }),
    fails("an object from outside for a callback", `produce(item, (draft) => { draft.name = "a"; });`, { produce: { effects: [], params: { 1: { runs: "now", params: { 0: { param: 0 } } } } } }, `const item = { name: "", tags: [] };`),
  ],
} as never);

const allowing = (functions: object, code: string) => ({ code: `import { ${names} } from "nested"; const log = () => console.log(1); ${code}`, settings: settings(functions) });
const restricted = { effects: ["lock"] };

new RuleTester({ languageOptions, settings: { "pure-program": { effects: { platform: browser } } } }).run("`effects` of a parameter, at any depth", plugin.rules["allowed-effects"], {
  valid: [
    allowing(gives(lock, restricted), `withLock((release) => release());`),
    allowing(gives(lock, restricted), `const run = (release: () => void) => release(); withLock(run);`),
    allowing(setup({ runs: "later", effects: [] }), `setup(() => () => {});`),
    allowing(start({ done: { runs: "later", effects: [] }, ready: later }), `start({ done: () => {}, ready: log });`),
    allowing(opens({ inside: { on: { effects: [], params: { 0: { runs: "later", effects: [] } } } } }), `open((api) => api.on(() => {}));`),
  ],
  invalid: [
    { ...allowing(gives(loud, restricted), `withLock((release) => release());`), errors: [{ messageId: "impure" }] },
    { ...allowing(gives(loud, restricted), `const run = (release: () => void) => release(); withLock(run);`), errors: [{ messageId: "impure" }] },
    { ...allowing(setup({ runs: "later", effects: [] }), `setup(() => log);`), errors: [{ messageId: "impure" }] },
    { ...allowing(setup({ runs: "later", effects: [] }), `const create = () => log; setup(create);`), errors: [{ messageId: "impure" }] },
    { ...allowing(start({ done: { runs: "later", effects: [] } }), `start({ done: log });`), errors: [{ messageId: "impure" }] },
    { ...allowing(start({ done: { runs: "later", effects: [] } }), `start({ done() { log(); } });`), errors: [{ messageId: "impure" }] },
    { ...allowing(start({ done: { runs: "later", effects: [] } }), `const all = { done: log }; start(all);`), errors: [{ messageId: "impure" }] },
    { ...allowing(start({ steps: { runs: "later", inside: { first: { runs: "later", effects: [] } } } }), `start({ steps: { first: log } });`), errors: [{ messageId: "impure" }] },
    { ...allowing(opens({ inside: { on: { effects: [], params: { 0: { runs: "later", effects: [] } } } } }), `open((api) => api.on(log));`), errors: [{ messageId: "impure" }] },
  ],
} as never);

new RuleTester({ languageOptions, settings: { "pure-program": { effects: { platform: browser } } } }).run("`effects` of a parameter for what a callback calls, by name", plugin.rules["allowed-effects"], {
  valid: [],
  invalid: [fails("it cannot be checked there", `open(run);`, opens({ inside: { on: { effects: [], params: { 0: { runs: "later", effects: [] } } } } }), `const run = (api: { on: (f: () => void) => void }) => api.on(log);`)],
} as never);

/** The examples in docs/libraries/callbacks.md. */
const examples = {
  transaction: {
    effects: ["lock"],
    params: { 0: { runs: "now", params: { 0: { inside: { query: { effects: ["lock"], params: { 1: { runs: "now", effects: [] } } } } } } } },
  },
  watch: { effects: ["lock"], params: { 0: later }, returns: { inside: { stop: lock } } },
};

new RuleTester({ languageOptions, settings: { "pure-program": { effects: { platform: browser } } } }).run("the examples in the documentation", plugin.rules["allowed-effects"], {
  valid: [
    passes("a query", `transaction((db) => db.query("", (row) => row.id));`, examples),
    passes("a watcher", `const { stop } = watch(log); stop();`, examples),
  ],
  invalid: [
    inMain("a query that logs", `transaction((db) => db.query("", (row) => { log(); return row.id; }));`, examples, { errors: [{ messageId: "notAllowed" }, { messageId: "impure" }] }),
    fails("a watcher", `const { stop } = watch(log); stop();`, { watch: { ...examples.watch, returns: { inside: { stop: loud } } } }),
  ],
} as never);
