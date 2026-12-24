// Finds every function of the language in the running Node.js, by JavaScript name.
const names =
  "Object Function Array Number Boolean String Symbol BigInt Math JSON Reflect Date RegExp Error AggregateError EvalError RangeError ReferenceError SyntaxError TypeError URIError SuppressedError Map Set WeakMap WeakSet WeakRef FinalizationRegistry Promise Proxy ArrayBuffer SharedArrayBuffer DataView Atomics Intl Temporal Iterator DisposableStack AsyncDisposableStack Int8Array Uint8Array Uint8ClampedArray Int16Array Uint16Array Int32Array Uint32Array BigInt64Array BigUint64Array Float16Array Float32Array Float64Array eval isNaN isFinite parseInt parseFloat escape unescape encodeURI encodeURIComponent decodeURI decodeURIComponent".split(
    " ",
  );
export const RUNTIME = new Map(),
  missing = [];
RUNTIME.holders = new Map();
const seen = new Map();
const isCtor = (f) => {
  try {
    Reflect.construct(Object, [], f);
    return true;
  } catch {
    return false;
  }
};
const kn = (k) => (typeof k === "symbol" ? `[${k.description}]` : k);
const walk = (v, n) => {
  if (v === null || !/^(object|function)$/.test(typeof v) || seen.has(v)) return;
  seen.set(v, n);
  RUNTIME.holders.set(n, v);
  if (typeof v === "function") RUNTIME.set(n, v);
  for (const k of Reflect.ownKeys(v)) {
    if (typeof v === "function" && ["name", "length", "arguments", "caller"].includes(k)) continue;
    const x = Object.getOwnPropertyDescriptor(v, k),
      m = n + (typeof k === "symbol" ? "" : ".") + kn(k);
    if (x.get) RUNTIME.set("get " + m, x.get);
    if (x.set) RUNTIME.set("set " + m, x.set);
    if ("value" in x) walk(x.value, m);
  }
};
const hid = {
  "%GeneratorPrototype%": Object.getPrototypeOf(function* () {}).prototype,
  "%AsyncGeneratorPrototype%": Object.getPrototypeOf(async function* () {}).prototype,
  "%AsyncIteratorPrototype%": Object.getPrototypeOf(Object.getPrototypeOf(async function* () {}).prototype),
  AsyncFunction: (async () => 1).constructor,
  GeneratorFunction: function* () {}.constructor,
  AsyncGeneratorFunction: async function* () {}.constructor,
  "%ArrayIteratorPrototype%": Object.getPrototypeOf([].values()),
  "%MapIteratorPrototype%": Object.getPrototypeOf(new Map().values()),
  "%SetIteratorPrototype%": Object.getPrototypeOf(new Set().values()),
  "%StringIteratorPrototype%": Object.getPrototypeOf(""[Symbol.iterator]()),
  "%RegExpStringIteratorPrototype%": Object.getPrototypeOf("".matchAll(/a/g)),
  "%IteratorHelperPrototype%": Object.getPrototypeOf([].values().map((x) => x)),
  "%WrapForValidIteratorPrototype%": Object.getPrototypeOf(Iterator.from({ next() {} })),
  "%TypedArray%": Object.getPrototypeOf(Int8Array),
  "%IntlSegmentsPrototype%": Object.getPrototypeOf(new Intl.Segmenter().segment("")),
  "%IntlSegmentIteratorPrototype%": Object.getPrototypeOf(new Intl.Segmenter().segment("")[Symbol.iterator]()),
};
seen.set(globalThis, "");
for (const n of names) {
  if (!(n in globalThis)) {
    missing.push(n);
    continue;
  }
  walk(globalThis[n], n);
}
for (const n in hid) walk(hid[n], n);
