// Runs every built-in on the examples in samples.js and reports what it did.
import { readFileSync } from "node:fs";
import { RUNTIME } from "./runtime.js";
import { K, samples } from "./samples.js";

const { functions, withoutTypeScriptName } = JSON.parse(
  readFileSync(new URL("../catalog.json", import.meta.url), "utf8"),
);

/** Entries by JavaScript name. */
export const byJsName = new Map(
  [...Object.values(functions), ...Object.values(withoutTypeScriptName)]
    .filter((entry) => !entry.contract)
    .map((entry) => [entry.js, entry]),
);

const INTRINSICS = new Set([...RUNTIME.values(), ...[...RUNTIME.values()].map((f) => f.prototype)]);
for (const f of [...INTRINSICS]) if (f) INTRINSICS.add(Object.getPrototypeOf(f));
const isObject = (value) => value !== null && (typeof value === "object" || typeof value === "function");
const isIterator = (value) =>
  isObject(value) && !Array.isArray(value) && typeof value.next === "function" && Symbol.iterator in value;
const classOf = (value) => Object.prototype.toString.call(value).slice(8, -1);
const isView = (value) => ArrayBuffer.isView(value);

/** The values directly inside an object. */
const insides = (value) => {
  const list = [];
  for (const key of Reflect.ownKeys(value)) {
    if (isView(value) && typeof key === "string" && /^\d+$/.test(key)) continue;
    const property = Object.getOwnPropertyDescriptor(value, key);
    list.push(property.value, property.get, property.set);
  }
  const prototype = Object.getPrototypeOf(value);
  if (prototype && !INTRINSICS.has(prototype)) list.push(prototype);
  if (value instanceof Map) for (const pair of Map.prototype.entries.call(value)) list.push(...pair);
  if (value instanceof Set) list.push(...Set.prototype.values.call(value));
  if (value instanceof WeakMap) for (const key of K) if (value.has(key)) list.push(key, value.get(key));
  if (value instanceof WeakSet) for (const key of K) if (value.has(key)) list.push(key);
  if (value instanceof WeakRef) list.push(value.deref());
  if (isView(value)) list.push(value.buffer);
  // The iterators in the samples go over this list.
  if (/^(Array|Map|Set) Iterator$/.test(classOf(value))) list.push(...K);
  return list.filter((item) => isObject(item) && !INTRINSICS.has(item));
};

const reachable = (root) => {
  const found = new Set();
  const visit = (value) => {
    if (!isObject(value) || found.has(value) || INTRINSICS.has(value)) return;
    found.add(value);
    insides(value).forEach(visit);
  };
  visit(root);
  return found;
};

/** Everything about a value that a program could see, as text. */
export const describe = (root) => {
  const ids = new Map();
  const visit = (value) => {
    if (typeof value === "symbol") return value.toString();
    if (!isObject(value)) return typeof value + ":" + (Object.is(value, -0) ? "-0" : String(value));
    if (INTRINSICS.has(value)) return "intrinsic";
    if (ids.has(value)) return `#${ids.get(value)}`;
    ids.set(value, ids.size);
    const parts = [classOf(value), Object.isExtensible(value)];
    if (value instanceof Date) parts.push(Date.prototype.getTime.call(value));
    if (value instanceof RegExp) parts.push(value.source, value.flags);
    if (value instanceof ArrayBuffer)
      parts.push(value.detached, value.byteLength, value.detached ? "" : new Uint8Array(value).join());
    if (value instanceof SharedArrayBuffer) parts.push(value.byteLength, new Uint8Array(value).join());
    if (typeof value === "function") return `function ${parts}`;
    if (/^Temporal/.test(classOf(value)) || value instanceof Intl.Locale) parts.push(value.toString());
    if (value instanceof DisposableStack || value instanceof AsyncDisposableStack) parts.push(value.disposed);
    for (const key of Reflect.ownKeys(value)) {
      if (key === "stack" || (isView(value) && /^\d+$/.test(String(key)))) continue;
      const { value: inner, get, set, ...flags } = Object.getOwnPropertyDescriptor(value, key);
      parts.push(String(key), JSON.stringify(flags), visit(inner), get ? visit(get) : "", set ? visit(set) : "");
    }
    parts.push("inside", ...insides(value).map(visit));
    // The keys of a map can be primitive.
    if (value instanceof Map) parts.push([...Map.prototype.entries.call(value)].flat().map(visit));
    if (value instanceof Set) parts.push([...Set.prototype.values.call(value)].map(visit));
    return `(${parts.join(" ")})`;
  };
  return visit(root);
};

const target = (js) => {
  const name = js.replace(/^new /, "");
  const f = RUNTIME.get(name);
  if (f) return f;
  // Intl.Collator.prototype.compare and format are functions that an accessor returns.
  if (RUNTIME.has(`get ${name}`)) {
    const key = name.slice(name.lastIndexOf(".") + 1);
    return function (...args) {
      return this[key](...args);
    };
  }
  // An alias, such as Set.prototype.keys.
  const path = name.match(/^(.*?)(?:\.([^.[]+)|\[Symbol\.(\w+)\])$/);
  const holder = path && RUNTIME.holders.get(path[1]);
  return holder ? holder[path[2] ?? Symbol[path[3]]] : globalThis[name];
};

const run = (js, f, [self, ...args]) =>
  js.startsWith("new ")
    ? Reflect.construct(f, args)
    : Reflect.apply(f, self === undefined ? RUNTIME.holders.get(js.slice(0, js.lastIndexOf("."))) : self, args);

/** Keeps rejected promises in the samples from stopping the program. */
const quiet = (values) => {
  for (const value of values) if (value instanceof Promise) value.catch(() => {});
  return values;
};

/** Reads the rest of an iterator, waits for a promise, and calls a function. */
const settle = async (value) => {
  try {
    if (value instanceof Promise)
      return await settle(await Promise.race([value, new Promise((resolve) => setTimeout(resolve, 5))]));
    if (isIterator(value)) return Array.from({ [Symbol.iterator]: () => value });
    if (isObject(value) && isObject(value.promise)) return value;
  } catch (error) {
    return error;
  }
  return value;
};

const isUserFunction = (value) =>
  typeof value === "function" &&
  !Function.prototype.toString.call(value).includes("[native code]") &&
  !/^class/.test(String(value));
const position = (index) => (index === 0 ? "this" : index - 1);

/** What a built-in did, over all of its samples. `undefined` if it does not exist here or has no samples. */
export const observe = async (js) => {
  const f = target(js);
  if (typeof f !== "function" || !samples[js]) return undefined;
  const seen = {
    mutates: new Set(),
    stores: new Set(),
    shares: new Set(),
    calls: new Set(),
    later: new Set(),
    returns: [],
    errors: [],
  };
  for (const sample of samples[js]) {
    const fresh = quiet(sample());
    let phase = "calls";
    const returned = [];
    const inputs = quiet(sample()).map((value, index) => {
      if (!isUserFunction(value)) return value;
      const wrapped = function (...args) {
        seen[phase].add(position(index));
        const result = new.target ? {} : value.apply(this, args);
        returned.push(result);
        return result;
      };
      return wrapped;
    });
    // The wrapped functions, so that only real changes show.
    const before = inputs.map(describe);
    const contents = inputs.map(reachable);
    let result;
    try {
      result = run(js, f, inputs);
      quiet([result]);
    } catch (error) {
      seen.errors.push(error);
      continue;
    }
    phase = "later";

    const kinds = [];
    if (!isObject(result)) kinds.push("primitive");
    inputs.forEach((input, index) => isObject(input) && input === result && kinds.push(position(index)));
    if (returned.includes(result)) kinds.push("callback");
    if (kinds.length === 0) {
      const memory = isView(result) ? result.buffer : result;
      const known =
        contents.some((set) => set.has(result) || set.has(memory)) ||
        INTRINSICS.has(result) ||
        returned.some((r) => reachable(r).has(result));
      kinds.push(known ? "inside" : "new");
    }
    seen.returns.push(kinds);

    inputs.forEach((input, index) => {
      if (!isIterator(input) && describe(input) !== before[index]) seen.mutates.add(position(index));
    });
    // Arguments, or their contents, that are now inside a changed object.
    inputs.forEach((holder, to) => {
      if (!seen.mutates.has(position(to))) return;
      const now = reachable(holder);
      inputs.forEach((_, from) => {
        if (from !== to && [...contents[from]].some((item) => now.has(item) && !contents[to].has(item)))
          seen.stores.add(position(from));
      });
      inputs.forEach((item, from) => {
        const holds = (list) => list.some((inner) => inner === item);
        if (
          from !== to &&
          !isObject(item) &&
          item !== undefined &&
          holder instanceof Set &&
          holds([...holder]) &&
          !holds([...fresh[to]])
        )
          seen.stores.add(position(from));
      });
    });

    await new Promise((resolve) => setImmediate(resolve));
    let final = await settle(result);
    if (isObject(final) && kinds[0] === "new") {
      const parts = new Set([...reachable(final)].filter((item) => item !== final || result instanceof Promise));
      contents.forEach((set, index) => {
        if ([...set].some((item) => parts.has(item))) seen.shares.add(position(index));
      });
    }
    // Things that run callbacks afterwards.
    if (js === "Function.prototype.bind") result();
    for (const [index, input] of inputs.entries()) {
      if (input instanceof DisposableStack && !input.disposed) input.dispose();
      if (input instanceof AsyncDisposableStack && !input.disposed) await input.disposeAsync();
      if (js.startsWith("Object.prototype.__define") && index === 0) {
        void input.y;
        Reflect.set(input, "y", 1);
      }
      if (isIterator(input) && input !== result) {
        const left = (iterator) => {
          try {
            return describe([...iterator]);
          } catch {
            return "broken";
          }
        };
        if (left(input) !== left(fresh[index])) seen.mutates.add(position(index));
      }
    }
  }
  return seen;
};

const CONVERSIONS = new Set([Symbol.toPrimitive, "toString", "valueOf"]);

/** An object that logs which hidden code it is asked to run. */
const probe = (log) => {
  const kindOf = (key) => {
    if (CONVERSIONS.has(key)) return "convert";
    if (key === Symbol.iterator || key === Symbol.asyncIterator) return "iterate";
    if (key === "then" || key === "toJSON") return key;
    if (key === Symbol.species || key === "constructor") return "species";
    return typeof key === "symbol" ? "symbols" : "getters";
  };
  return new Proxy(
    {},
    {
      get: (_, key) => {
        // Array.isArray, instanceof and Object.prototype.toString look at this too.
        log.add(kindOf(key));
        if (key === Symbol.toPrimitive) return () => 1;
        return undefined;
      },
    },
  );
};

/** Which hidden code (getters, toString...) each argument is asked to run. */
export const probeImplicit = async (js) => {
  const f = target(js);
  if (typeof f !== "function" || !samples[js] || /^(eval|Atomics\.wait|new Proxy)/.test(js)) return undefined;
  const seen = {};
  const claimed = byJsName.get(js).implicit ?? {};
  const add = (kind, at) => (seen[kind] ??= new Set()).add(at);
  for (const sample of samples[js]) {
    const highest = Math.max(
      quiet(sample()).length - 2,
      f.length - 1,
      ...Object.values(claimed).flat().filter(Number.isInteger),
    );
    for (let at = -1; at <= highest; at++) {
      const inputs = quiet(sample());
      const log = new Set();
      while (inputs.length < at + 2) inputs.push(undefined);
      if (at === -1) {
        // An array with a strange element stands for "or its contents".
        if (!Array.isArray(inputs[0])) continue;
        inputs[0][0] = probe(log);
      } else if (typeof inputs[at + 1] === "function") continue;
      else inputs[at + 1] = probe(log);
      try {
        const result = run(js, f, inputs);
        if (result instanceof Promise) {
          result.catch(() => {});
          await new Promise((resolve) => setTimeout(resolve, 1));
        }
      } catch {}
      for (const kind of log) add(kind, at === -1 ? "this" : Math.min(at, byJsName.get(js).rest ?? at));
    }
  }
  return seen;
};

/** What each built-in gives for its samples, as text. */
export const results = async () => {
  const all = {};
  for (const [js, entry] of byJsName) {
    const f = target(js);
    if (typeof f !== "function" || !samples[js]) continue;
    all[js] = [];
    for (const sample of samples[js]) {
      const inputs = quiet(sample());
      try {
        const result = await settle(run(js, f, inputs));
        all[js].push(entry.returns === "this" ? "this" : describe(result));
      } catch (error) {
        all[js].push(String(error));
      }
    }
  }
  return all;
};
