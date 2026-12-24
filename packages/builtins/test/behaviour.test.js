// Runs the built-ins and compares what they do with what the catalog says. Needs Node.js 26 or later, which has Temporal.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { test } from "node:test";
import { byJsName, observe, probeImplicit, results } from "./harness.js";
import { RUNTIME } from "./runtime.js";

/** What a program cannot see, so what this test cannot check: hidden lists, and callbacks that depend on memory being cleaned up. */
const NOT_VISIBLE = {
  "AsyncDisposableStack.prototype.adopt": ["mutates", "stores"],
  "AsyncDisposableStack.prototype.defer": ["mutates", "stores"],
  "AsyncDisposableStack.prototype.move": ["shares"],
  "AsyncDisposableStack.prototype.use": ["mutates", "stores", "later"],
  "DisposableStack.prototype.adopt": ["mutates", "stores"],
  "DisposableStack.prototype.defer": ["mutates", "stores"],
  "DisposableStack.prototype.move": ["shares"],
  "DisposableStack.prototype.use": ["mutates", "stores", "later"],
  "FinalizationRegistry.prototype.register": ["mutates", "stores"],
  "FinalizationRegistry.prototype.unregister": ["mutates"],
  "Function.prototype.bind": ["shares"],
  "Iterator.prototype[Symbol.dispose]": ["mutates"],
  "Proxy.revocable": ["shares", "later"],
  "new FinalizationRegistry": ["shares", "later"],
  "new Proxy": ["shares", "later", "returns"],
};

const text = (list) => [...list].map(String).sort().join(", ") || "nothing";

const intrinsics = () =>
  [...RUNTIME].map(([name, f]) =>
    [f, f.prototype].filter(Boolean).map((holder) =>
      Reflect.ownKeys(holder).map((key) => {
        const { value, get, set } = Object.getOwnPropertyDescriptor(holder, key);
        return [name, key, value, get, set];
      }),
    ),
  );

test("the built-ins do what the catalog says", async () => {
  const wrong = [];
  const before = intrinsics();
  let count = 0;
  for (const [js, entry] of byJsName) {
    const seen = await observe(js);
    if (!seen) continue;
    count++;
    const skip = NOT_VISIBLE[js] ?? [];
    for (const error of seen.errors) wrong.push(`${js}: the sample throws ${error}`);
    for (const field of ["mutates", "stores", "shares", "calls", "later"]) {
      if (skip.includes(field)) continue;
      const [says, does] = [text(entry[field] ?? []), text(seen[field])];
      if (says !== does) wrong.push(`${js}: ${field} says ${says}, but it is ${does}`);
    }
    const allowed = [entry.returns, ...(entry.unless ?? []).map((exception) => exception.returns)].map(String);
    for (const kinds of seen.returns) {
      // "inside" is the careful answer for anything that is not new.
      const fits = kinds.some(
        (kind) =>
          allowed.includes(String(kind)) || (allowed.includes("inside") && kind !== "new" && kind !== "primitive"),
      );
      if (!fits && !skip.includes("returns")) wrong.push(`${js}: returns says ${allowed}, but it is ${kinds}`);
    }
    for (const [kind, positions] of Object.entries((await probeImplicit(js)) ?? {})) {
      const missed = [...positions].filter((position) => !entry.implicit?.[kind]?.includes(position));
      if (missed.length > 0) wrong.push(`${js}: implicit.${kind} misses ${missed}`);
    }
  }
  assert.deepEqual(wrong, []);
  assert.deepEqual(intrinsics(), before, "a sample changed a built-in object");
  assert.ok(count > 800, `only ${count} built-ins were run`);
});

test("every built-in of this version of Node.js is in the catalog", () => {
  // V8 only, so not in the standard. Function.prototype is itself a function that does nothing.
  const known = /^(Error\.(captureStackTrace|prepareStackTrace)|Function\.prototype|.*\.constructor\.constructor)$/;
  const missing = [...RUNTIME.keys()].filter(
    (name) => !byJsName.has(name) && !byJsName.has(`new ${name}`) && !known.test(name),
  );
  assert.deepEqual(missing, []);
});

test("only the listed functions depend on the time zone, the locale or the moment", () => {
  const run = (TZ, locale) =>
    JSON.parse(
      execFileSync(process.execPath, [new URL("./results.js", import.meta.url).pathname], {
        env: { ...process.env, TZ, LC_ALL: locale, LANG: locale },
        encoding: "utf8",
        maxBuffer: 1e8,
      }),
    );
  const first = run("America/New_York", "en_US.UTF-8");
  const changed = (other) => Object.keys(first).filter((js) => JSON.stringify(first[js]) !== JSON.stringify(other[js]));
  const wrong = [];
  const check = (other, reason, fits) => {
    for (const js of changed(other)) if (!fits(byJsName.get(js))) wrong.push(`${js} depends on the ${reason}`);
  };
  const reads = (what) => (entry) =>
    entry.effects.length > 0 ||
    entry.environment?.includes(what) ||
    // The locale and time zone of these are read when the object is made, so the constructor has them.
    /^(get )?Intl\.\w+\.prototype/.test(entry.js);
  check(run("America/New_York", "en_US.UTF-8"), "moment", (entry) => entry.effects.length > 0);
  check(run("Asia/Tokyo", "en_US.UTF-8"), "time zone", reads("timeZone"));
  check(run("America/New_York", "sv_SE.UTF-8"), "locale", reads("locale"));
  assert.deepEqual(wrong, []);
});
