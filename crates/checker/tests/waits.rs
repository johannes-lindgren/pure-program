//! Checks that other code can undo during an `await`: `if (user.name) { await save(); user.name.length }`.

mod cases;

use cases::{Case, check, check_messages, check_together};

const RULE: &str = "no-unsafe-narrowing";

const USERS: &str = r#"
interface Address { city?: string | undefined; street: string }
interface User { name?: string | undefined; nick: string | undefined; age: number | null; address?: Address | undefined; tags?: string[] | undefined }
declare const save: () => Promise<void>;
declare const load: () => Promise<User>;
declare const isOpen: boolean;
declare const onClick: (run: () => void) => void;
"#;

/// Each way to change a value elsewhere.
const CHANGES: &[Case] = &[
    (
        "a property that another function clears",
        r#"
const logOut = (user: User) => { user.name = undefined };
export const f = async (user: User) => {
  if (user.name !== undefined) {
    await save();
    return user.name.length; // error
  }
  return 0;
};"#,
    ),
    (
        "a function declaration",
        r#"
function logOut(user: User) { user.name = undefined; }
export async function f(user: User) {
  if (user.name !== undefined) {
    await save();
    user.name.length; // error
  }
}"#,
    ),
    (
        "delete",
        r#"
export const clear = (user: User) => { delete user.name };
export const f = async (user: User) => {
  if (user.name !== undefined) {
    await save();
    user.name.length; // error
  }
};"#,
    ),
    (
        "null",
        r#"
export const clear = (user: User) => { user.age = null };
export const f = async (user: User) => {
  if (user.age !== null) {
    await save();
    user.age.toFixed(); // error
  }
};"#,
    ),
    (
        "a value that can be missing",
        r#"
export const rename = (user: User, name: string | undefined) => { user.name = name };
export const f = async (user: User) => {
  if (user.name !== undefined) {
    await save();
    user.name.length; // error
  }
};"#,
    ),
    (
        "a pattern",
        r#"
export const swap = (one: User, other: User) => { [one.nick, other.nick] = [other.nick, one.nick] };
export const f = async (user: User) => {
  if (user.nick !== undefined) {
    await save();
    user.nick.length; // error
  }
};"#,
    ),
    (
        "a variable of the module",
        r#"
let current: User | undefined;
export const logIn = (user: User) => { current = user };
export const logOut = () => { current = undefined };
export const f = async () => {
  if (current === undefined) return;
  await save();
  current.nick; // error
};"#,
    ),
    (
        "an object of the module",
        r#"
const session: { user: User | null } = { user: null };
export const logOut = () => { session.user = null };
export const f = async () => {
  if (session.user === null) return;
  await save();
  session.user.nick; // error
};"#,
    ),
    (
        "the code of the module itself",
        r#"
const session: { user: { name: string } | null } = { user: { name: "Ann" } };
const greet = async (): Promise<string> => {
  if (session.user === null) return "nobody";
  await save();
  return session.user.name; // error
};
const greeting = greet();
session.user = null;
console.log(await greeting);"#,
    ),
    (
        "a variable that the module itself sets",
        r#"
let current: { name: string } | null = { name: "Ann" };
const greet = async (): Promise<string> => {
  if (current === null) return "nobody";
  await save();
  return current.name; // error
};
const greeting = greet();
current = null;
console.log(await greeting);"#,
    ),
    (
        "a method that clears a field",
        r#"
export class Store {
  user: User | undefined;
  logOut() { this.user = undefined; }
  async save() {
    if (this.user === undefined) return;
    await save();
    this.user.nick; // error
  }
}"#,
    ),
    (
        "a private field",
        r#"
export class Store {
  #user: User | undefined;
  logIn(user: User) { this.#user = user; }
  logOut() { this.#user = undefined; }
  async save() {
    if (this.#user === undefined) return;
    await save();
    this.#user.nick; // error
  }
}"#,
    ),
    (
        "a field that other code clears",
        r#"
export class Store { user: User | undefined }
export const logOut = (store: Store) => { store.user = undefined };
export const f = async (store: Store) => {
  if (!store.user) return;
  await save();
  store.user.nick; // error
};"#,
    ),
    (
        "a field with an arrow function",
        r#"
export class Store {
  user: User | undefined;
  logOut = () => { this.user = undefined; };
  save = async () => {
    if (this.user === undefined) return;
    await save();
    this.user.nick; // error
  };
}"#,
    ),
    (
        "a list that gets shorter",
        r#"
const queue: User[] = [];
export const next = () => queue.shift();
export const f = async () => {
  if (queue[0] === undefined) return;
  await save();
  queue[0].nick; // error
};"#,
    ),
    (
        "a list in a field",
        r#"
export class Queue {
  items: User[] = [];
  next() { return this.items.shift(); }
  async run() {
    if (this.items[0] === undefined) return;
    await save();
    this.items[0].nick; // error
  }
}"#,
    ),
    (
        "a list in a private field",
        r#"
export class Queue {
  #items: User[] = [];
  next() { return this.#items.shift(); }
  async run() {
    if (this.#items[0] === undefined) return;
    await save();
    this.#items[0].nick; // error
  }
}"#,
    ),
    (
        "an entry that is deleted",
        r#"
const users: Record<string, User> = {};
export const remove = (id: string) => { delete users[id] };
export const f = async (id: string) => {
  if (users[id] === undefined) return;
  await save();
  users[id].nick; // error
};"#,
    ),
    (
        "a function that gets the object",
        r#"
const session: { user?: User | undefined } = {};
const clear = (each: { user?: User | undefined }) => { each.user = undefined };
export const logOut = () => { clear(session) };
export const f = async () => {
  if (session.user === undefined) return;
  await save();
  session.user.nick; // error
};"#,
    ),
    (
        "something further inside",
        r#"
export const move = (user: User) => { user.address = undefined };
export const f = async (user: User) => {
  if (user.address?.city !== undefined) {
    await save();
    user.address.city; // error
  }
};"#,
    ),
    (
        "another assignment operator",
        r#"
let retries: number | undefined;
export const reset = () => { retries = undefined };
export const add = () => { retries ??= 0; retries++ };
export const f = async () => {
  if (retries === undefined) return;
  await save();
  retries.toFixed(); // error
};"#,
    ),
];

/// Everything that TypeScript takes for a check.
const CHECKS: &[Case] = &[
    (
        "an assignment",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async (user: User) => {
  user.name = "Ann";
  await save();
  user.name.length; // error
};"#,
    ),
    (
        "an early return",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async (user: User) => {
  if (!user.name) return;
  await save();
  user.name.length; // error
};"#,
    ),
    (
        "a throw",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async (user: User) => {
  if (user.name === undefined) throw new Error("no name");
  await save();
  user.name.length; // error
};"#,
    ),
    (
        "typeof",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async (user: User) => {
  if (typeof user.name === "string") {
    await save();
    user.name.length; // error
  }
};"#,
    ),
    (
        "a type guard",
        r#"
export const clear = (user: User) => { user.name = undefined };
const isText = (value: unknown): value is string => typeof value === "string";
export const f = async (user: User) => {
  if (isText(user.name)) {
    await save();
    user.name.length; // error
  }
};"#,
    ),
    (
        "an assertion function",
        r#"
export const clear = (user: User) => { user.name = undefined };
function assertThere(value: unknown): asserts value is {} { if (value == null) throw new Error("nothing"); }
export const f = async (user: User) => {
  assertThere(user.name);
  await save();
  user.name.length; // error
};"#,
    ),
    (
        "and",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async (user: User) => user.name !== undefined && (await load()).age !== null && user.name.length > 1; // error"#,
    ),
    (
        "a condition in an expression",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async (user: User) => user.name ? [await load(), user.name.length] : []; // error"#,
    ),
    (
        "a default",
        r#"
export const clear = (user: User) => { user.address = undefined };
export const f = async (user: User) => {
  user.address ??= { street: "Main" };
  await save();
  user.address.street; // error
};"#,
    ),
];

/// Each place where code can wait, and where the value is used.
const PLACES: &[Case] = &[
    (
        "a variable with the result",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async (user: User) => {
  if (user.name === undefined) return;
  const other = await load();
  user.name.length + (other.age ?? 0); // error
};"#,
    ),
    (
        "in the same call",
        r#"
export const clear = (user: User) => { user.name = undefined };
declare const print: (...parts: unknown[]) => void;
export const f = async (user: User) => {
  if (user.name === undefined) return;
  print(await load(), user.name.length); // error
};"#,
    ),
    (
        "before the wait in the same call",
        r#"
export const clear = (user: User) => { user.name = undefined };
declare const print: (...parts: unknown[]) => void;
export const f = async (user: User) => {
  if (user.name === undefined) return;
  print(user.name.length, await load());
};"#,
    ),
    (
        "only given to what is waited for",
        r#"
export const clear = (user: User) => { user.name = undefined };
declare const send: (name: string) => Promise<void>;
export const f = async (user: User) => {
  if (user.name === undefined) return;
  await send(user.name);
};"#,
    ),
    (
        "given to the second wait",
        r#"
export const clear = (user: User) => { user.name = undefined };
declare const send: (name: string) => Promise<void>;
export const f = async (user: User) => {
  if (user.name === undefined) return;
  await send(user.name);
  await send(user.name); // error
};"#,
    ),
    (
        "in one branch",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async (user: User) => {
  if (user.name === undefined) return;
  if (isOpen) {
    await save();
  } else {
    user.name.length;
  }
  user.name.length; // error
};"#,
    ),
    (
        "a branch that returns",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async (user: User) => {
  if (user.name === undefined) return;
  if (isOpen) {
    await save();
    return;
  }
  user.name.length;
};"#,
    ),
    (
        "a loop",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async (user: User) => {
  if (user.name === undefined) return;
  for (let index = 0; index < 3; index++) {
    user.name.length; // error
    await save();
  }
};"#,
    ),
    (
        "a loop that checks each time",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async (user: User) => {
  while (user.name !== undefined) {
    user.name.length;
    await save();
  }
};"#,
    ),
    (
        "for await",
        r#"
export const clear = (user: User) => { user.name = undefined };
declare const lines: AsyncIterable<string>;
export const f = async (user: User) => {
  if (user.name === undefined) return;
  for await (const line of lines) {
    user.name.length + line.length; // error
  }
};"#,
    ),
    (
        "after for await",
        r#"
export const clear = (user: User) => { user.name = undefined };
declare const lines: AsyncIterable<string>;
export const f = async (user: User) => {
  if (user.name === undefined) return;
  for await (const line of lines) {
    line.length;
  }
  user.name.length; // error
};"#,
    ),
    (
        "for await with a check inside",
        r#"
export const clear = (user: User) => { user.name = undefined };
declare const lines: AsyncIterable<string>;
export const f = async (user: User) => {
  for await (const line of lines) {
    if (user.name !== undefined) user.name.length + line.length;
  }
};"#,
    ),
    (
        "try and finally",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async (user: User) => {
  if (user.name === undefined) return;
  try {
    await save();
  } finally {
    user.name.length; // error
  }
};"#,
    ),
    (
        "a wait at the top of the module",
        r#"
const session: { user: User | undefined } = { user: await load() };
onClick(() => { session.user = undefined });
if (session.user !== undefined) {
  await save();
  session.user.nick; // error
}"#,
    ),
    (
        "a wait in another function",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = (user: User) => {
  if (user.name === undefined) return;
  const later = async () => { await save() };
  user.name.length;
  void later();
};"#,
    ),
    (
        "a pattern",
        r#"
export const clear = (user: User) => { user.nick = undefined };
export const f = async (user: User): Promise<string> => {
  if (user.nick === undefined) return "";
  await save();
  const { nick } = user; // error
  return nick;
};"#,
    ),
    (
        "a function that is awaited and changes it",
        r#"
const clear = async (user: User) => { await save(); user.name = undefined };
export const f = async (user: User) => {
  if (user.name === undefined) return;
  await clear(user);
  user.name.length; // error
};"#,
    ),
    (
        "all at once",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async (user: User) => {
  if (user.name === undefined) return;
  await Promise.all([save(), load()]);
  user.name.length; // error
};"#,
    ),
];

/// Variables and objects that belong to the function that waits.
const OWN: &[Case] = &[
    (
        "an object that nobody else has",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async () => {
  const user: User = { nick: undefined, age: null };
  user.name = "Ann";
  await save();
  return user.name.length;
};"#,
    ),
    (
        "an object that something else got before",
        r#"
const users: User[] = [];
export const clear = () => { for (const user of users) user.name = undefined };
export const f = async () => {
  const user: User = { nick: undefined, age: null };
  users.push(user);
  user.name = "Ann";
  await save();
  return user.name.length; // error
};"#,
    ),
    (
        "an object that something else gets later",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async () => {
  const user: User = { nick: undefined, age: null };
  user.name = "Ann";
  await save();
  user.name.length;
  clear(user);
};"#,
    ),
    (
        "a variable that only the function sets",
        r#"
export const f = async () => {
  let user: User | undefined;
  user = await load();
  await save();
  user.nick;
  user = undefined;
};"#,
    ),
    (
        "a variable that a listener clears",
        r#"
export const f = async () => {
  let user: User | undefined = await load();
  onClick(() => { user = undefined });
  await save();
  user.nick; // error
};"#,
    ),
    (
        "a listener that is added later",
        r#"
export const f = async () => {
  let user: User | undefined = await load();
  await save();
  user.nick;
  onClick(() => { user = undefined });
};"#,
    ),
    (
        "a timer",
        r#"
export const f = async () => {
  let user: User | undefined = await load();
  setTimeout(() => { user = undefined }, 10);
  await save();
  user.nick; // error
};"#,
    ),
    (
        "a promise",
        r#"
export const f = async () => {
  let user: User | undefined = await load();
  void save().then(() => { user = undefined });
  await save();
  user.nick; // error
};"#,
    ),
    (
        "a callback that runs right away",
        r#"
export const f = async (list: number[]) => {
  let user: User | undefined = await load();
  list.forEach(() => { user = undefined });
  user = await load();
  await save();
  user.nick;
};"#,
    ),
    (
        "a function that only this one calls",
        r#"
export const f = async () => {
  let user: User | undefined = await load();
  const reset = () => { user = undefined };
  await save();
  user.nick;
  reset();
};"#,
    ),
    (
        "a function that is given to something else",
        r#"
export const f = async () => {
  let user: User | undefined = await load();
  const reset = () => { user = undefined };
  onClick(reset);
  await save();
  user.nick; // error
};"#,
    ),
    (
        "a function that a listener calls",
        r#"
export const f = async () => {
  let user: User | undefined = await load();
  const reset = () => { user = undefined };
  onClick(() => { reset() });
  await save();
  user.nick; // error
};"#,
    ),
    (
        "a function declaration that is given to something else",
        r#"
export const f = async () => {
  let user: User | undefined = await load();
  onClick(reset);
  await save();
  user.nick; // error
  function reset() { user = undefined; }
};"#,
    ),
    (
        "an async function that nobody waits for",
        r#"
export const f = async () => {
  let user: User | undefined = await load();
  const reset = async () => { await save(); user = undefined };
  void reset();
  await save();
  user.nick; // error
};"#,
    ),
    (
        "an async function that is done",
        r#"
export const f = async () => {
  let user: User | undefined = await load();
  const reset = async () => { await save(); user = undefined };
  await reset();
  user = await load();
  await save();
  user.nick;
};"#,
    ),
    (
        "a function in an object",
        r#"
export const f = async () => {
  let user: User | undefined = await load();
  const actions = { reset: () => { user = undefined } };
  onClick(actions.reset);
  await save();
  user.nick; // error
};"#,
    ),
    (
        "a variable of the function around it",
        r#"
export const make = () => {
  let user: User | undefined;
  return {
    logOut: () => { user = undefined },
    logIn: async () => {
      user = await load();
      await save();
      user.nick; // error
    },
  };
};"#,
    ),
    (
        "set by the function around it before",
        r#"
export const make = () => {
  let user: User | undefined;
  user = undefined;
  return async () => {
    user = { nick: "Ann", age: null };
    await save();
    user.nick;
  };
};"#,
    ),
    (
        "set by the function around it after",
        r#"
export const make = () => {
  let user: User | undefined = { nick: "Ann", age: null };
  const run = async () => {
    if (user === undefined) return;
    await save();
    user.nick; // error
  };
  void run();
  user = undefined;
};"#,
    ),
];

const HARMLESS: &[Case] = &[
    (
        "nothing changes it",
        r#"
export const f = async (user: User) => {
  if (user.name === undefined) return;
  await save();
  user.name.length;
};"#,
    ),
    (
        "only values that fit",
        r#"
export const rename = (user: User) => { user.name = "Bob" };
export const f = async (user: User) => {
  if (user.name === undefined) return;
  await save();
  user.name.length;
};"#,
    ),
    (
        "another property",
        r#"
export const clear = (user: User) => { user.nick = undefined };
export const f = async (user: User) => {
  if (user.name === undefined) return;
  await save();
  user.name.length;
};"#,
    ),
    (
        "the same property of another type",
        r#"
interface Pet { name?: string | undefined }
export const clear = (pet: Pet) => { pet.name = undefined };
export const f = async (user: User) => {
  if (user.name === undefined) return;
  await save();
  user.name.length;
};"#,
    ),
    (
        "a constant",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async (user: User) => {
  const name = user.name;
  if (name === undefined) return;
  await save();
  name.length;
};"#,
    ),
    (
        "a constant from a pattern",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async (user: User) => {
  const { name } = user;
  if (name === undefined) return;
  await save();
  name.length;
};"#,
    ),
    (
        "a parameter",
        r#"
export const f = async (name: string | undefined) => {
  if (name === undefined) return;
  await save();
  name.length;
};"#,
    ),
    (
        "checked again",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async (user: User) => {
  if (user.name === undefined) return;
  await save();
  if (user.name === undefined) return;
  user.name.length;
};"#,
    ),
    (
        "checked with a question mark",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async (user: User) => {
  if (user.name === undefined) return;
  await save();
  user.name?.length;
};"#,
    ),
    (
        "checked after the wait",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async (user: User) => {
  await save();
  if (user.name === undefined) return;
  user.name.length;
};"#,
    ),
    (
        "used where nothing is fine",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async (user: User): Promise<string | undefined> => {
  if (user.name === undefined) return "";
  await save();
  return user.name;
};"#,
    ),
    (
        "a constructor",
        r#"
export class Store {
  user: User | undefined;
  constructor() { this.user = undefined; }
  async save() {
    if (this.user === undefined) return;
    await save();
    this.user.nick;
  }
}"#,
    ),
    (
        "an object that is being built",
        r#"
export const make = (): User => {
  const user: User = { nick: undefined, age: null };
  user.name = undefined;
  return user;
};
export const f = async (user: User) => {
  if (user.name === undefined) return;
  await save();
  user.name.length;
};"#,
    ),
    (
        "a variable that never gets another value",
        r#"
export const f = async (user: User | undefined) => {
  if (user === undefined) return;
  await save();
  user.nick;
};"#,
    ),
    (
        "a list that only grows",
        r#"
const queue: User[] = [];
export const add = (user: User) => { queue.push(user) };
export const f = async () => {
  if (queue[0] === undefined) return;
  await save();
  queue[0].nick;
};"#,
    ),
    (
        "a function that does not wait",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async (user: User) => {
  if (user.name === undefined) return;
  user.name.length;
  await save();
};"#,
    ),
    (
        "a readonly field",
        r#"
export class Store {
  constructor(readonly user: User | undefined) {}
  async save() {
    if (this.user === undefined) return;
    await save();
    this.user.nick;
  }
}"#,
    ),
];

/// With the rule for conditions that are always the same.
const CONDITIONS: &[Case] = &[
    (
        "the second check is needed",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async (user: User) => {
  if (user.name === undefined) return;
  await save();
  if (user.name === undefined) return;
  user.name.length;
};"#,
    ),
    (
        "also if nothing in the project changes it",
        r#"
export const f = async (signal: AbortSignal) => {
  if (signal.aborted) return;
  await save();
  if (signal.aborted) return;
};"#,
    ),
    (
        "a property that nothing changes",
        r#"
export const f = async (user: User) => {
  if (user.name === undefined) return;
  await save();
  if (user.name === undefined) return;
};"#,
    ),
    (
        "a second check with no wait in between",
        r#"
export const f = async (user: User) => {
  await save();
  if (user.name === undefined) return;
  if (user.name === undefined) return; // error
};"#,
    ),
    (
        "a constant",
        r#"
export const f = async (user: User) => {
  const { name } = user;
  if (name === undefined) return;
  await save();
  if (name === undefined) return; // error
};"#,
    ),
    (
        "an object that nobody else has",
        r#"
export const f = async () => {
  const user: User = { nick: undefined, age: null };
  user.name = "Ann";
  await save();
  if (user.name === undefined) return; // error
};"#,
    ),
];

/// These can go wrong too, but nobody tells.
const MISSED: &[Case] = &[
    (
        "nothing in the project changes it, but a library could",
        r#"
declare const request: { body: string | null };
export const f = async () => {
  if (request.body === null) return;
  await save();
  request.body.length;
};"#,
    ),
    (
        "the same function runs twice",
        r#"
let user: User | undefined;
export const f = async () => {
  user = await load();
  await save();
  user.nick;
  user = undefined;
};"#,
    ),
    (
        "a generator",
        r#"
export const clear = (user: User) => { user.name = undefined };
export const f = function* (user: User) {
  if (user.name === undefined) return;
  yield 1;
  user.name.length;
};"#,
    ),
    (
        "a property that tells which type it is",
        r#"
type Shape = { kind: "circle"; radius: number } | { kind: "square"; size: { width: number } };
export const change = (shape: Shape) => { (shape as { kind: string }).kind = "circle" };
export const f = async (shape: Shape) => {
  if (shape.kind !== "square") return;
  await save();
  shape.size.width;
};"#,
    ),
];

/// The first file has what the second one uses.
const FILES: &[Case] = &[
    (
        "the types and changes",
        r#"
export interface Session { user: User | undefined; token: string | undefined }
export const session: Session = { user: undefined, token: undefined };
export const logOut = (each: Session) => { each.user = undefined };
export let count: number | undefined;
export const reset = () => { count = undefined };
export const start = () => { count = 1 };"#,
    ),
    (
        "a property that another file clears",
        r#"
import { session } from "./case0";
export const f = async () => {
  if (session.user === undefined || session.token === undefined) return;
  await save();
  session.token.length;
  session.user.nick; // error
};"#,
    ),
    (
        "a variable that another file clears",
        r#"
import { count } from "./case0";
export const f = async () => {
  if (count === undefined) return;
  await save();
  count.toFixed(); // error
};"#,
    ),
];

/// What the error says, word by word.
const MESSAGES: &[(Case, &str)] = &[
    (
        (
            "a check",
            r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async (user: User) => {
  if (user.name === undefined) return;
  await save();
  user.name.length;
};"#,
        ),
        "While `await save()` (line 11) waited, other code may have changed `user.name`, in `user.name = undefined` (case0.tsx:8), so the check on line 10 no longer counts. Here, `user.name` can be `string | undefined`. Check `user.name` again after the `await`, or save it before the `await` and use that: `const name = user.name`.",
    ),
    (
        (
            "an assignment",
            r#"
let current: User | undefined;
export const logOut = () => { current = undefined };
export const f = async () => {
  current = await load();
  await save();
  current.nick;
};"#,
        ),
        "While `await save()` (line 12) waited, other code may have changed `current`, in `current = undefined` (case1.tsx:9), so what line 11 assigns no longer counts. Here, `current` can be `User | undefined`. Check `current` again after the `await`, or save it before the `await` and use that: `const saved = current`.",
    ),
    (
        (
            "for await",
            r#"
export const clear = (user: User) => { user.name = undefined };
export const f = async (user: User, lines: AsyncIterable<string>) => {
  if (user.name === undefined) return;
  for await (const line of lines) {
    user.name.length + line.length;
  }
};"#,
        ),
        "While `for await` (line 11) waited, other code may have changed `user.name`, in `user.name = undefined` (case2.tsx:8), so the check on line 10 no longer counts. Here, `user.name` can be `string | undefined`. Check `user.name` again after the wait, or save it before the wait and use that: `const name = user.name`.",
    ),
    (
        (
            "what is waited for changes it itself",
            r#"
const clear = async (user: User) => { user.name = undefined };
export const f = async (user: User) => {
  if (user.name === undefined) return;
  await clear(user);
  user.name.length;
};"#,
        ),
        "`clear(user)` (line 11) may have changed `user.name`, in `user.name = undefined` (case3.tsx:8), so the check on line 10 no longer counts. Here, `user.name` can be `string | undefined`. Check `user.name` again after the call, or save it before the call and use that: `const name = user.name`.",
    ),
];

#[test]
fn files() {
    check("wait-files", RULE, USERS, FILES);
}

#[test]
fn messages() {
    check_messages("wait-messages", RULE, USERS, MESSAGES);
}

#[test]
fn changes() {
    check("wait-changes", RULE, USERS, CHANGES);
}

#[test]
fn checks() {
    check("wait-checks", RULE, USERS, CHECKS);
}

#[test]
fn places() {
    check("wait-places", RULE, USERS, PLACES);
}

#[test]
fn own() {
    check("wait-own", RULE, USERS, OWN);
}

#[test]
fn harmless() {
    check("wait-harmless", RULE, USERS, HARMLESS);
}

#[test]
fn does_not_find_everything() {
    check("wait-missed", RULE, USERS, MISSED);
}

#[test]
fn conditions() {
    let rules = [RULE, "no-unnecessary-condition"];
    check_together("wait-conditions", &rules, USERS, CONDITIONS);
}
