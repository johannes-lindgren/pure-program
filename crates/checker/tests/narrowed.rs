//! Checks that a function undoes: `if (user.name) { clearName(user); user.name.length }`.

mod cases;

use cases::{Case, check, check_messages, check_together};

const RULE: &str = "no-unsafe-narrowing";

const USERS: &str = r#"
interface Address { city?: string; street: string }
interface User { name?: string | undefined; nick: string | undefined; age: number | null; address?: Address | undefined; tags?: string[] | undefined }
type Circle = { kind: "circle"; radius: number };
type Square = { kind: "square"; size: number };
type Shape = Circle | Square;
declare const isOpen: boolean;
declare const other: User;
const clearName = (user: User) => { user.name = undefined };
const clearNick = (user: User) => { user.nick = undefined };
const birthday = (user: User) => { user.age = (user.age ?? 0) + 1 };
const read = (user: User) => user.name;
"#;

/// Each way to change a value in a function.
const CHANGES: &[Case] = &[
    (
        "sets undefined",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    clearName(user);
    return user.name.length; // error
  }
  return 0;
};"#,
    ),
    (
        "a function declaration",
        r#"
function clear(user: User) { user.name = undefined; }
function f(user: User) {
  if (user.name !== undefined) {
    clear(user);
    user.name.length; // error
  }
}"#,
    ),
    (
        "a function that is declared later",
        r#"
function f(user: User) {
  if (user.name !== undefined) {
    clear(user);
    user.name.length; // error
  }
}
function clear(user: User) { user.name = undefined; }"#,
    ),
    (
        "delete",
        r#"
const clear = (user: User) => { delete user.name };
const f = (user: User) => {
  if (user.name !== undefined) {
    clear(user);
    user.name.length; // error
  }
};"#,
    ),
    (
        "sets null",
        r#"
const clear = (user: User) => { user.age = null };
const f = (user: User) => {
  if (user.age !== null) {
    clear(user);
    user.age.toFixed(); // error
  }
};"#,
    ),
    (
        "sets a value that can be undefined",
        r#"
const rename = (user: User, name: string | undefined) => { user.name = name };
const f = (user: User) => {
  if (user.name !== undefined) {
    rename(user, "Ann");
    user.name.length; // error
  }
};"#,
    ),
    (
        "sets it only sometimes",
        r#"
const clear = (user: User) => { if (isOpen) user.name = undefined };
const f = (user: User) => {
  if (user.name !== undefined) {
    clear(user);
    user.name.length; // error
  }
};"#,
    ),
    (
        "through another function",
        r#"
const clearAll = (user: User) => { clearName(user) };
const clearMore = (user: User) => { clearAll(user) };
const f = (user: User) => {
  if (user.name !== undefined) {
    clearMore(user);
    user.name.length; // error
  }
};"#,
    ),
    (
        "a function that calls itself",
        r#"
const clear = (user: User, times: number): void => { if (times > 0) clear(user, times - 1); else user.name = undefined };
const f = (user: User) => {
  if (user.name !== undefined) {
    clear(user, 3);
    user.name.length; // error
  }
};"#,
    ),
    (
        "the second argument",
        r#"
const clear = (times: number, user: User) => { user.name = undefined };
const f = (user: User) => {
  if (user.name !== undefined) {
    clear(1, user);
    user.name.length; // error
  }
};"#,
    ),
    (
        "a default value for a parameter",
        r#"
const clear = (user: User = other) => { user.name = undefined };
const f = (user: User) => {
  if (user.name !== undefined) {
    clear(user);
    user.name.length; // error
  }
};"#,
    ),
    (
        "a variable in the function",
        r#"
const clear = (user: User) => { const same = user; same.name = undefined };
const f = (user: User) => {
  if (user.name !== undefined) {
    clear(user);
    user.name.length; // error
  }
};"#,
    ),
    (
        "a pattern in the parameter",
        r#"
const clear = ({ address }: User) => { if (address) address.city = undefined! };
const f = (user: User) => {
  if (user.address?.city !== undefined) {
    clear(user);
    user.address.city.length;
  }
};"#,
    ),
    (
        "an object around it",
        r#"
const clear = (options: { user: User }) => { options.user.name = undefined };
const f = (user: User) => {
  if (user.name !== undefined) {
    clear({ user });
    user.name.length; // error
  }
};"#,
    ),
    (
        "an object around it, taken apart",
        r#"
const clear = ({ who }: { who: User }) => { who.name = undefined };
const f = (user: User) => {
  if (user.name !== undefined) {
    clear({ who: user });
    user.name.length; // error
  }
};"#,
    ),
    (
        "a list around it",
        r#"
const clear = (users: User[]) => { for (const user of users) user.name = undefined };
const f = (user: User) => {
  if (user.name !== undefined) {
    clear([user]);
    user.name.length; // error
  }
};"#,
    ),
    (
        "forEach in the function",
        r#"
const clear = (users: User[]) => { users.forEach((user) => { user.name = undefined }) };
const f = (user: User) => {
  if (user.name !== undefined) {
    clear([user]);
    user.name.length; // error
  }
};"#,
    ),
    (
        "a pattern that assigns",
        r#"
const clear = (user: User, name: string | undefined) => { [user.name] = [name] };
const f = (user: User) => {
  if (user.name !== undefined) {
    clear(user, "");
    user.name.length; // error
  }
};"#,
    ),
    (
        "a name in brackets",
        r#"
const clear = (user: User) => { user["name"] = undefined };
const f = (user: User) => {
  if (user.name !== undefined) {
    clear(user);
    user["name"].length; // error
  }
};"#,
    ),
    (
        "a name that is not known",
        r#"
const clear = (user: User, key: "name" | "nick") => { user[key] = undefined };
const f = (user: User) => {
  if (user.name !== undefined) {
    clear(user, "name");
    user.name.length; // error
  }
};"#,
    ),
    (
        "Object.assign",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    Object.assign(user, { name: undefined });
    user.name.length; // error
  }
};"#,
    ),
    (
        "Object.assign in a function",
        r#"
const update = (user: User, changes: Partial<User>) => { Object.assign(user, changes) };
const f = (user: User) => {
  if (user.name !== undefined) {
    update(user, {});
    user.name.length; // error
  }
};"#,
    ),
    (
        "a generic function",
        r#"
const clear = <T extends User>(user: T): T => { user.name = undefined; return user };
const f = (user: User) => {
  if (user.name !== undefined) {
    clear(user);
    user.name.length; // error
  }
};"#,
    ),
    (
        "a method of an object",
        r#"
const users = { clear(user: User) { user.name = undefined } };
const f = (user: User) => {
  if (user.name !== undefined) {
    users.clear(user);
    user.name.length; // error
  }
};"#,
    ),
    (
        "a static method",
        r#"
class Users { static clear(user: User) { user.name = undefined } }
const f = (user: User) => {
  if (user.name !== undefined) {
    Users.clear(user);
    user.name.length; // error
  }
};"#,
    ),
    (
        "a constructor",
        r#"
class Cleaner { constructor(user: User) { user.name = undefined } }
const f = (user: User) => {
  if (user.name !== undefined) {
    new Cleaner(user);
    user.name.length; // error
  }
};"#,
    ),
    (
        "a tag of a template",
        r#"
const clear = (texts: TemplateStringsArray, user: User) => { user.name = undefined };
const f = (user: User) => {
  if (user.name !== undefined) {
    clear`${user}`;
    user.name.length; // error
  }
};"#,
    ),
    (
        "a function that is called where it is written",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    ((each: User) => { each.name = undefined })(user);
    user.name.length; // error
  }
};"#,
    ),
    (
        "a function that another one returns",
        r#"
const cleaner = () => (user: User) => { user.name = undefined };
const clear = cleaner();
const f = (user: User) => {
  if (user.name !== undefined) {
    clear(user);
    user.name.length; // error
  }
};"#,
    ),
    (
        "an async function that is waited for",
        r#"
const clear = async (user: User) => { await Promise.resolve(); user.name = undefined };
const f = async (user: User) => {
  if (user.name !== undefined) {
    await clear(user);
    user.name.length; // error
  }
};"#,
    ),
    (
        "an async function before its first await",
        r#"
const clear = async (user: User) => { user.name = undefined; await Promise.resolve() };
const f = (user: User) => {
  if (user.name !== undefined) {
    void clear(user);
    user.name.length; // error
  }
};"#,
    ),
];

/// Each way that TypeScript learns more about a value.
const CHECKS: &[Case] = &[
    (
        "truthiness",
        r#"
const f = (user: User) => {
  if (user.name) {
    clearName(user);
    user.name.length; // error
  }
};"#,
    ),
    (
        "&&",
        r#"
const clear = (user: User) => { user.name = undefined; return true };
const f = (user: User) => user.name && clear(user) && user.name.length; // error"#,
    ),
    (
        "a conditional expression",
        r#"
const clear = (user: User) => { user.name = undefined; return true };
const f = (user: User) => user.name ? [clear(user), user.name.length] : []; // error"#,
    ),
    (
        "an early return",
        r#"
const f = (user: User) => {
  if (!user.name) return 0;
  clearName(user);
  return user.name.length; // error
};"#,
    ),
    (
        "an early throw",
        r#"
const f = (user: User) => {
  if (user.name === undefined) throw new Error("no name");
  clearName(user);
  return user.name.length; // error
};"#,
    ),
    (
        "an early continue",
        r#"
const f = (users: User[]) => {
  for (const user of users) {
    if (user.name === undefined) continue;
    clearName(user);
    user.name.length; // error
  }
};"#,
    ),
    (
        "an assignment",
        r#"
const f = (user: User) => {
  user.name = "Ann";
  clearName(user);
  return user.name.length; // error
};"#,
    ),
    (
        "typeof",
        r#"
const f = (user: User) => {
  if (typeof user.name === "string") {
    clearName(user);
    user.name.length; // error
  }
};"#,
    ),
    (
        "compared with null",
        r#"
const f = (user: User) => {
  if (user.name != null) {
    clearName(user);
    user.name.length; // error
  }
};"#,
    ),
    (
        "compared with a value",
        r#"
const f = (user: User) => {
  if (user.name === "Ann") {
    clearName(user);
    user.name.length; // error
  }
};"#,
    ),
    (
        "a switch",
        r#"
const f = (user: User) => {
  switch (typeof user.name) {
    case "string":
      clearName(user);
      user.name.length; // error
  }
};"#,
    ),
    (
        "instanceof",
        r#"
interface Box { value: Date | string }
const clear = (box: Box) => { box.value = "" };
const f = (box: Box) => {
  if (box.value instanceof Date) {
    clear(box);
    box.value.getTime(); // error
  }
};"#,
    ),
    (
        "a guard about a property",
        r#"
const isText = (value: unknown): value is string => typeof value === "string";
const f = (user: User) => {
  if (isText(user.name)) {
    clearName(user);
    user.name.length; // error
  }
};"#,
    ),
    (
        "a guard about the whole object",
        r#"
const hasName = (user: User): user is User & { name: string } => user.name !== undefined;
const f = (user: User) => {
  if (hasName(user)) {
    clearName(user);
    user.name.length; // error
  }
};"#,
    ),
    (
        "an assertion function",
        r#"
function assertName(user: User): asserts user is User & { name: string } { if (user.name === undefined) throw new Error("no name") }
const f = (user: User) => {
  assertName(user);
  clearName(user);
  user.name.length; // error
};"#,
    ),
    (
        "?? =",
        r#"
const f = (user: User) => {
  user.name ??= "Ann";
  clearName(user);
  user.name.length; // error
};"#,
    ),
    (
        "a while loop",
        r#"
const f = (user: User) => {
  while (user.name) {
    clearName(user);
    user.name.length; // error
  }
};"#,
    ),
    (
        "an optional chain",
        r#"
interface State { user?: User | undefined }
const logout = (state: State) => { state.user = undefined };
const f = (state: State) => {
  if (state.user?.name) {
    logout(state);
    state.user.nick; // error
  }
};"#,
    ),
    (
        "in",
        r#"
type Item = { a: string } | { b: string };
interface Box { item: Item }
const change = (box: Box) => { box.item = { b: "" } };
const f = (box: Box) => {
  if ("a" in box.item) {
    change(box);
    box.item.a.length; // error
  }
};"#,
    ),
    (
        "a literal",
        r#"
interface Door { state: "open" | "closed" }
const close = (door: Door) => { door.state = "closed" };
declare const enter: (state: "open") => void;
const f = (door: Door) => {
  if (door.state === "open") {
    close(door);
    enter(door.state); // error
  }
};"#,
    ),
];

/// Objects whose type depends on one of their properties.
const KINDS: &[Case] = &[
    (
        "the property that tells the type",
        r#"
interface Mutable { kind: "a" | "b" }
type One = { kind: "a"; text: string } | { kind: "b"; size: number };
const change = (one: One) => { one.kind = "b" };
const f = (one: One) => {
  if (one.kind === "a") {
    change(one);
    one.text.length; // error
  }
};"#,
    ),
    (
        "the whole shape in an object",
        r#"
interface Box { shape: Shape }
const change = (box: Box) => { box.shape = { kind: "square", size: 1 } };
const f = (box: Box) => {
  if (box.shape.kind === "circle") {
    change(box);
    box.shape.radius; // error
  }
};"#,
    ),
    (
        "the same kind again",
        r#"
interface Box { shape: Shape }
const change = (box: Box) => { box.shape = { kind: "circle", radius: 1 } };
const f = (box: Box) => {
  if (box.shape.kind === "circle") {
    change(box);
    box.shape.radius;
  }
};"#,
    ),
    (
        "another property",
        r#"
const grow = (shape: Shape) => { if (shape.kind === "circle") shape.radius = 2 };
const f = (shape: Shape) => {
  if (shape.kind === "circle") {
    grow(shape);
    shape.radius;
  }
};"#,
    ),
    (
        "a state that may be missing stays there",
        r#"
type One = { kind: "a"; text: string } | { kind: "b"; size: number };
const change = (one: One) => { one.kind = "b" };
const f = (one: One | undefined) => {
  if (one?.kind === "a") {
    change(one);
    one.kind;
    one.text; // error
  }
};"#,
    ),
];

/// Checks inside of objects, and of lists.
const PLACES: &[Case] = &[
    (
        "a property of a property",
        r#"
const move = (user: User) => { if (user.address) delete user.address.city };
const f = (user: User) => {
  if (user.address?.city !== undefined) {
    move(user);
    user.address.street;
    user.address.city.length; // error
  }
};"#,
    ),
    (
        "the object around a property",
        r#"
const move = (user: User) => { user.address = { street: "" } };
const f = (user: User) => {
  if (user.address?.city !== undefined) {
    move(user);
    user.address.street;
    user.address.city.length; // error
  }
};"#,
    ),
    (
        "an inner object is passed",
        r#"
const clear = (address: Address) => { delete address.city };
const f = (user: User) => {
  if (user.address?.city !== undefined) {
    clear(user.address);
    user.address.city.length; // error
  }
};"#,
    ),
    (
        "an item of a list",
        r#"
const clear = (list: (string | undefined)[]) => { list[0] = undefined };
const f = (list: (string | undefined)[]) => {
  if (list[0] !== undefined) {
    clear(list);
    list[0].length; // error
  }
};"#,
    ),
    (
        "shift",
        r#"
const f = (list: string[]) => {
  if (list[0] !== undefined) {
    list.shift();
    list[0].length; // error
  }
};"#,
    ),
    (
        "pop in a function",
        r#"
const drop = (list: string[]) => { list.pop() };
const f = (list: string[]) => {
  if (list[0] !== undefined) {
    drop(list);
    list[0].length; // error
  }
};"#,
    ),
    (
        "splice",
        r#"
const f = (list: string[]) => {
  if (list[0] !== undefined) {
    list.splice(0, 1);
    list[0].length; // error
  }
};"#,
    ),
    (
        "length = 0",
        r#"
const empty = (list: string[]) => { list.length = 0 };
const f = (list: string[]) => {
  if (list[0] !== undefined) {
    empty(list);
    list[0].length; // error
  }
};"#,
    ),
    (
        "push keeps the items",
        r#"
const f = (list: string[]) => {
  if (list[0] !== undefined) {
    list.push("a");
    list[0].length;
  }
};"#,
    ),
    (
        "push in a function",
        r#"
const add = (list: string[]) => { list.push("a") };
const f = (list: string[]) => {
  if (list[0] !== undefined) {
    add(list);
    list[0].length;
  }
};"#,
    ),
    (
        "a list that is only read",
        r#"
const f = (list: string[]) => {
  if (list[0] !== undefined) {
    list.map((text) => text.length);
    list.slice(1);
    list.join();
    list[0].length;
  }
};"#,
    ),
    (
        "a key",
        r#"
const evict = (cache: Record<string, User>, key: string) => { delete cache[key] };
const f = (cache: Record<string, User>, key: string) => {
  if (cache[key] !== undefined) {
    evict(cache, key);
    cache[key].nick; // error
  }
};"#,
    ),
    (
        "a list in an object",
        r#"
const clear = (user: User) => { user.tags = undefined };
const f = (user: User) => {
  if (user.tags) {
    clear(user);
    user.tags.length; // error
  }
};"#,
    ),
];

/// Functions that change what they see around them.
const AROUND: &[Case] = &[
    (
        "a variable of the module",
        r#"
let current: User | undefined;
const logout = () => { current = undefined };
const f = () => {
  if (current) {
    logout();
    current.nick; // error
  }
};"#,
    ),
    (
        "a property of an object of the module",
        r#"
const state: { user?: User | undefined } = {};
const logout = () => { state.user = undefined };
const f = () => {
  if (state.user) {
    logout();
    state.user.nick; // error
  }
};"#,
    ),
    (
        "through another function",
        r#"
const state: { user?: User | undefined } = {};
const logout = () => { state.user = undefined };
const leave = () => { logout() };
const f = () => {
  if (state.user) {
    leave();
    state.user.nick; // error
  }
};"#,
    ),
    (
        "a variable of the function",
        r#"
const f = () => {
  let name: string | undefined = isOpen ? "Ann" : undefined;
  const clear = () => { name = undefined };
  if (name !== undefined) {
    clear();
    name.length; // error
  }
};"#,
    ),
    (
        "passed on by the function",
        r#"
const state: User = other;
const clear = () => { clearName(state) };
const f = () => {
  if (state.name) {
    clear();
    state.name.length; // error
  }
};"#,
    ),
    (
        "a callback that runs right away",
        r#"
const f = (user: User, list: number[]) => {
  if (user.name) {
    list.forEach(() => { user.name = undefined });
    user.name.length; // error
  }
};"#,
    ),
    (
        "a callback that our own function runs",
        r#"
const run = (work: () => void) => { work() };
const f = (user: User) => {
  if (user.name) {
    run(() => { user.name = undefined });
    user.name.length; // error
  }
};"#,
    ),
    (
        "a callback that runs later",
        r#"
const f = (user: User) => {
  if (user.name) {
    setTimeout(() => { user.name = undefined }, 10);
    user.name.length;
  }
};"#,
    ),
    (
        "a function that starts a timer",
        r#"
const clearLater = (user: User) => { setTimeout(() => { user.name = undefined }, 10) };
const f = (user: User) => {
  if (user.name) {
    clearLater(user);
    user.name.length;
  }
};"#,
    ),
    (
        "a function that starts a timer for another function",
        r#"
let current: User | undefined;
const logout = () => { current = undefined };
const logoutLater = () => { setTimeout(logout, 10) };
const f = () => {
  if (current) {
    logoutLater();
    current.nick;
  }
};"#,
    ),
    (
        "then",
        r#"
let current: User | undefined;
const f = () => {
  if (current) {
    void Promise.resolve().then(() => { current = undefined });
    current.nick;
  }
};"#,
    ),
    (
        "a handler that is only kept",
        r#"
let current: User | undefined;
const handlers: (() => void)[] = [];
const listen = () => { handlers.push(() => { current = undefined }) };
const f = () => {
  if (current) {
    listen();
    current.nick;
  }
};"#,
    ),
    (
        "an async function after its first await",
        r#"
let current: User | undefined;
const refresh = async () => { await Promise.resolve(); current = undefined };
const f = () => {
  if (current) {
    void refresh();
    current.nick;
  }
};"#,
    ),
    (
        "another variable with the same name",
        r#"
let current: User | undefined;
const logout = () => { let current: User | undefined; current = undefined; return current };
const f = () => {
  if (current) {
    logout();
    current.nick;
  }
};"#,
    ),
    (
        "only read",
        r#"
let current: User | undefined;
const log = () => { console.log(current) };
const f = () => {
  if (current) {
    log();
    current.nick;
  }
};"#,
    ),
    (
        "filled",
        r#"
let current: User | undefined;
const login = () => { current = other };
const f = () => {
  if (current) {
    login();
    current.nick;
  }
};"#,
    ),
];

/// Classes that change themselves.
const CLASSES: &[Case] = &[
    (
        "a method of the same class",
        r#"
class Session {
  user: User | undefined;
  logout() { this.user = undefined }
  f() {
    if (this.user) {
      this.logout();
      this.user.nick; // error
    }
  }
}"#,
    ),
    (
        "a method that calls another one",
        r#"
class Session {
  user: User | undefined;
  logout() { this.user = undefined }
  close() { this.logout() }
  f() {
    if (this.user) {
      this.close();
      this.user.nick; // error
    }
  }
}"#,
    ),
    (
        "a private field",
        r#"
class Session {
  #user: User | undefined;
  logout() { this.#user = undefined }
  f() {
    if (this.#user) {
      this.logout();
      this.#user.nick; // error
    }
  }
}"#,
    ),
    (
        "an arrow function as a field",
        r#"
class Session {
  user: User | undefined;
  logout = () => { this.user = undefined };
  f() {
    if (this.user) {
      this.logout();
      this.user.nick; // error
    }
  }
}"#,
    ),
    (
        "an arrow function as a field of another object",
        r#"
class Session { user: User | undefined; logout = () => { this.user = undefined } }
const f = (session: Session, second: Session) => {
  if (session.user) {
    second.logout();
    session.user.nick;
    session.logout();
    session.user.nick; // error
  }
};"#,
    ),
    (
        "a method of another object",
        r#"
class Session { user: User | undefined; logout() { this.user = undefined } }
const f = (session: Session) => {
  if (session.user) {
    session.logout();
    session.user.nick; // error
  }
};"#,
    ),
    (
        "a method of another object of the same class",
        r#"
class Session { user: User | undefined; logout() { this.user = undefined } }
const f = (session: Session, second: Session) => {
  if (session.user) {
    second.logout();
    session.user.nick;
  }
};"#,
    ),
    (
        "a method of an object in a field",
        r#"
class Store { user: User | undefined; clear() { this.user = undefined } }
class App {
  store = new Store();
  f() {
    if (this.store.user) {
      this.store.clear();
      this.store.user.nick; // error
    }
  }
}"#,
    ),
    (
        "a method of a parent class",
        r#"
class Base { user: User | undefined; logout() { this.user = undefined } }
class Session extends Base {
  f() {
    if (this.user) {
      this.logout();
      this.user.nick; // error
    }
  }
}"#,
    ),
    (
        "a method that only reads",
        r#"
class Session {
  user: User | undefined;
  size() { return this.user?.nick }
  f() {
    if (this.user) {
      this.size();
      this.user.nick;
    }
  }
}"#,
    ),
    (
        "a callback with this",
        r#"
class Session {
  user: User | undefined;
  f(list: number[]) {
    if (this.user) {
      list.forEach(() => { this.user = undefined });
      this.user.nick; // error
    }
  }
}"#,
    ),
    (
        "a method that changes another field",
        r#"
class Session {
  user: User | undefined;
  count = 0;
  add() { this.count += 1 }
  f() {
    if (this.user) {
      this.add();
      this.user.nick;
    }
  }
}"#,
    ),
    (
        "an async method",
        r#"
class Session {
  user: User | undefined;
  async refresh() { await Promise.resolve(); this.user = undefined }
  async f() {
    if (this.user) {
      await this.refresh();
      this.user.nick; // error
    }
  }
}"#,
    ),
];

/// The ways around it that the error names, and others.
const FIXES: &[Case] = &[
    (
        "save it first",
        r#"
const f = (user: User) => {
  const name = user.name;
  if (name !== undefined) {
    clearName(user);
    name.length;
  }
};"#,
    ),
    (
        "save it after the check",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    const name = user.name;
    clearName(user);
    name.length;
  }
};"#,
    ),
    (
        "take it out first",
        r#"
const f = (user: User) => {
  const { name } = user;
  if (name !== undefined) {
    clearName(user);
    name.length;
  }
};"#,
    ),
    (
        "check again with if",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    clearName(user);
    if (user.name !== undefined) user.name.length;
  }
};"#,
    ),
    (
        "check again with ?.",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    clearName(user);
    user.name?.length;
  }
};"#,
    ),
    (
        "check again with &&",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    clearName(user);
    return user.name && user.name.length;
  }
  return 0;
};"#,
    ),
    (
        "check again with ??",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    clearName(user);
    (user.name ?? "").length;
  }
};"#,
    ),
    (
        "check again with typeof",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    clearName(user);
    if (typeof user.name === "string") user.name.length;
  }
};"#,
    ),
    (
        "check again with a guard",
        r#"
const isText = (value: unknown): value is string => typeof value === "string";
const f = (user: User) => {
  if (user.name !== undefined) {
    clearName(user);
    if (isText(user.name)) user.name.length;
  }
};"#,
    ),
    (
        "check again with an assertion function",
        r#"
function assertText(value: unknown): asserts value is string { if (typeof value !== "string") throw new Error("no text") }
const f = (user: User) => {
  if (user.name !== undefined) {
    clearName(user);
    assertText(user.name);
    user.name.length;
  }
};"#,
    ),
    (
        "check again with an early return",
        r#"
const f = (user: User) => {
  if (user.name === undefined) return;
  clearName(user);
  if (!user.name) return;
  user.name.length;
};"#,
    ),
    (
        "check again with a switch",
        r#"
const f = (user: User) => {
  if (user.name === undefined) return;
  clearName(user);
  switch (user.name) {
    case undefined: return;
    default: user.name.length;
  }
};"#,
    ),
    (
        "assign it again",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    clearName(user);
    user.name = "Ann";
    user.name.length;
  }
};"#,
    ),
    (
        "a wider type",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    clearName(user);
    const name: string | undefined = user.name;
    return name;
  }
  return "";
};"#,
    ),
    (
        "call it first",
        r#"
const f = (user: User) => {
  clearName(user);
  if (user.name !== undefined) user.name.length;
};"#,
    ),
    (
        "pass a copy",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    clearName({ ...user });
    user.name.length;
  }
};"#,
    ),
    (
        "never used again",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    clearName(user);
  }
};"#,
    ),
];

/// Calls that do not undo the check.
const HARMLESS: &[Case] = &[
    (
        "a list that gets longer inside of one of several types",
        r#"
type Output = { type: "text"; text: string; parts: string[] } | { type: "refusal"; refusal: string };
const add = (output: { parts: string[] }) => { output.parts.push("more") };
const f = (output: Output) => {
  if (output.type !== "text" || output.parts.length > 3) return;
  add(output);
  output.text;
};"#,
    ),
    (
        "a property without a known name",
        r#"
type Output = { type: "text"; text: string } | { type: "refusal"; refusal: string };
const set = (output: Record<string, unknown>, key: string) => { output[key] = 1 };
const f = (output: Output) => {
  if (output.type !== "text") return;
  set(output, "more");
  output.text;
};"#,
    ),
    (
        "options that can also be a boolean",
        r#"
interface Options { size: number; name?: string }
const fill = (one: Options, other: Options) => { one.size = other.size };
const f = (holder: { video: boolean | Options }, other: Options) => {
  if (typeof holder.video !== "object") return;
  fill(holder.video, other);
  holder.video.size;
};"#,
    ),
    (
        "a type that has itself inside",
        r#"
type Nested = string | readonly Nested[] | undefined;
declare const encode: (value: Nested) => string;
const f = (value: Nested, list: Nested[]) => {
  if (value === undefined) return;
  list.push(value);
  [...list].sort().map((each) => encode(each));
  value.length;
};"#,
    ),
    (
        "a function that reads",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    read(user);
    user.name.length;
  }
};"#,
    ),
    (
        "a function that changes another property",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    birthday(user);
    clearNick(user);
    user.name.length;
  }
};"#,
    ),
    (
        "another object",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    clearName(other);
    user.name.length;
  }
};"#,
    ),
    (
        "a function that puts another text",
        r#"
const rename = (user: User) => { user.name = "Ann" };
const f = (user: User) => {
  if (user.name !== undefined) {
    rename(user);
    user.name.length;
  }
};"#,
    ),
    (
        "a function that puts a text that it gets",
        r#"
const rename = (user: User, name: string) => { user.name = name };
const f = (user: User) => {
  if (user.name !== undefined) {
    rename(user, "Ann");
    user.name.length;
  }
};"#,
    ),
    (
        "a function that puts a number for a number",
        r#"
const f = (user: User) => {
  if (user.age !== null) {
    birthday(user);
    user.age.toFixed();
  }
};"#,
    ),
    (
        "a function that changes a copy",
        r#"
const without = (user: User) => { const copy = { ...user }; copy.name = undefined; return copy };
const f = (user: User) => {
  if (user.name !== undefined) {
    without(user);
    user.name.length;
  }
};"#,
    ),
    (
        "a call in another branch",
        r#"
const f = (user: User) => {
  if (user.name === undefined) return;
  if (isOpen) {
    clearName(user);
  } else {
    user.name.length;
  }
};"#,
    ),
    (
        "a call before a return",
        r#"
const f = (user: User) => {
  if (user.name === undefined) return;
  if (isOpen) {
    clearName(user);
    return;
  }
  user.name.length;
};"#,
    ),
    (
        "a use before the call",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    user.name.length;
    clearName(user);
  }
};"#,
    ),
    (
        "an argument of the call itself",
        r#"
const clear = (user: User, size: number) => { user.name = undefined; return size };
const f = (user: User) => {
  if (user.name !== undefined) {
    clear(user, user.name.length);
  }
};"#,
    ),
    (
        "a parameter that gets another value",
        r#"
const change = (user: User) => { user = other; return user };
const f = (user: User) => {
  if (user.name !== undefined) {
    change(user);
    user.name.length;
  }
};"#,
    ),
    (
        "used as what it can be",
        r#"
declare const show: (name: string | undefined) => void;
const f = (user: User) => {
  if (user.name !== undefined) {
    clearName(user);
    show(user.name);
    `${user.name}`;
  }
};"#,
    ),
    (
        "a function that cannot be followed",
        r#"
declare const unknown: (user: User) => void;
const f = (user: User) => {
  if (user.name !== undefined) {
    unknown(user);
    user.name.length;
  }
};"#,
    ),
    (
        "a value without a check",
        r#"
const f = (user: User) => {
  clearName(user);
  user.name?.length;
  user.nick?.length;
};"#,
    ),
    (
        "errors of functions that never return",
        r#"
const fail = (user: User): never => { user.name = undefined; throw new Error("no") };
const f = (user: User) => {
  if (user.name === undefined) fail(user);
  return 1;
};"#,
    ),
];

/// Where the use is, and what the code around the call looks like.
const USES: &[Case] = &[
    (
        "passed as an argument",
        r#"
declare const show: (name: string) => void;
const f = (user: User) => {
  if (user.name !== undefined) {
    clearName(user);
    show(user.name); // error
  }
};"#,
    ),
    (
        "a variable with a type",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    clearName(user);
    const name: string = user.name; // error
    return name;
  }
  return "";
};"#,
    ),
    (
        "a variable without a type",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    clearName(user);
    const name = user.name; // error
    return name.length;
  }
  return 0;
};"#,
    ),
    (
        "a pattern",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    clearName(user);
    const { name } = user; // error
    return name.length;
  }
  return 0;
};"#,
    ),
    (
        "a result with a type",
        r#"
const f = (user: User): string => {
  if (user.name === undefined) return "";
  clearName(user);
  return user.name; // error
};"#,
    ),
    (
        "a property of a new object",
        r#"
const f = (user: User): { name: string } => {
  if (user.name === undefined) return { name: "" };
  clearName(user);
  return { name: user.name }; // error
};"#,
    ),
    (
        "a sum",
        r#"
const clear = (user: User) => { user.age = null };
const f = (user: User) => {
  if (user.age === null) return 0;
  clear(user);
  return user.age * 2; // error
};"#,
    ),
    (
        "a loop over it",
        r#"
const clear = (user: User) => { user.tags = undefined };
const f = (user: User) => {
  if (!user.tags) return;
  clear(user);
  for (const tag of user.tags) console.log(tag); // error
};"#,
    ),
    (
        "a spread",
        r#"
const clear = (user: User) => { user.tags = undefined };
const f = (user: User) => {
  if (!user.tags) return [];
  clear(user);
  return [...user.tags]; // error
};"#,
    ),
    (
        "each use",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    clearName(user);
    user.name.length; // error
    user.name.trim(); // error
  }
};"#,
    ),
    (
        "two values",
        r#"
const clear = (user: User) => { user.name = undefined; user.nick = undefined };
const f = (user: User) => {
  if (user.name !== undefined && user.nick !== undefined) {
    clear(user);
    user.name.length; // error
    user.nick.length; // error
  }
};"#,
    ),
    (
        "only one of two values",
        r#"
const f = (user: User) => {
  if (user.name !== undefined && user.nick !== undefined) {
    clearName(user);
    user.nick.length;
    user.name.length; // error
  }
};"#,
    ),
    (
        "two calls",
        r#"
const f = (user: User) => {
  if (user.name !== undefined && user.nick !== undefined) {
    clearName(user);
    clearNick(user);
    user.name.length; // error
    user.nick.length; // error
  }
};"#,
    ),
    (
        "a call in a condition",
        r#"
const clear = (user: User) => { user.name = undefined; return true };
const f = (user: User) => {
  if (user.name !== undefined) {
    if (clear(user)) user.name.length; // error
  }
};"#,
    ),
    (
        "a call in a variable",
        r#"
const clear = (user: User) => { user.name = undefined; return 1 };
const f = (user: User) => {
  if (user.name !== undefined) {
    const count = clear(user);
    return count + user.name.length; // error
  }
  return 0;
};"#,
    ),
    (
        "a later argument of the same call",
        r#"
const clear = (user: User) => { user.name = undefined; return 1 };
declare const show: (count: number, size: number) => void;
const f = (user: User) => {
  if (user.name !== undefined) {
    show(clear(user), user.name.length); // error
  }
};"#,
    ),
    (
        "a call in a call",
        r#"
const clear = (user: User) => { user.name = undefined; return user };
const f = (user: User) => {
  if (user.name !== undefined) {
    birthday(clear(user));
    user.name.length; // error
  }
};"#,
    ),
    (
        "a call in a chain",
        r#"
const users = { clear(user: User) { user.name = undefined; return { count: 1 } } };
declare const maybe: typeof users | undefined;
const f = (user: User) => {
  if (user.name !== undefined) {
    const count = maybe?.clear(user).count;
    return [count, user.name.length]; // error
  }
  return [];
};"#,
    ),
    (
        "an if without braces",
        r#"
const f = (user: User) => {
  if (user.name === undefined) return;
  if (isOpen) clearName(user);
  user.name.length; // error
};"#,
    ),
    (
        "a call in try",
        r#"
const f = (user: User) => {
  if (user.name === undefined) return;
  try { clearName(user) } catch { return }
  user.name.length; // error
};"#,
    ),
    (
        "a call in finally",
        r#"
const f = (user: User) => {
  if (user.name === undefined) return;
  try { read(user) } finally { clearName(user) }
  user.name.length; // error
};"#,
    ),
    (
        "later in a loop",
        r#"
const f = (user: User) => {
  if (user.name === undefined) return;
  for (const each of [1, 2]) {
    user.name.length; // error
    clearName(user);
  }
};"#,
    ),
    (
        "a loop that checks each time",
        r#"
const f = (user: User) => {
  for (const each of [1, 2]) {
    if (user.name === undefined) return;
    user.name.length;
    clearName(user);
  }
};"#,
    ),
    (
        "the arrow function returns the call",
        r#"
const f = (user: User) => {
  const clear = () => clearName(user);
  if (user.name === undefined) return;
  clear();
  user.name.length; // error
};"#,
    ),
    (
        "code at the top of a module",
        r#"
const user: User = { nick: "", age: 1 };
if (user.name !== undefined) {
  clearName(user);
  user.name.length; // error
}"#,
    ),
    (
        "a non-null assertion on the way",
        r#"
const f = (user: User) => {
  if (user.address!.city !== undefined) {
    delete_(user.address!);
    user.address!.city.length; // error
  }
};
const delete_ = (address: Address) => { delete address.city };"#,
    ),
    (
        "JSX",
        r#"
declare global { namespace JSX { interface IntrinsicElements { p: { title: string } } interface Element { type: string } } }
const F = ({ user }: { user: User }) => {
  if (user.name === undefined) return null;
  clearName(user);
  return <p title={user.name} />; // error
};"#,
    ),
    (
        "types with emoji before the call",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    console.log("🙂🙂", clearName(user), "🙂");
    user.name.length; // error
  }
};"#,
    ),
];

/// What docs/correctness/undone-checks.md says that the rule does not find. If one of these is found, that is fine, but the page has to change.
const MISSED: &[Case] = &[
    (
        "another name",
        r#"
const f = (user: User) => {
  const same = user;
  if (user.name !== undefined) {
    clearName(same);
    user.name.length;
  }
};"#,
    ),
    (
        "a getter",
        r#"
class Session { user: User | undefined; get size() { this.user = undefined; return 1 } }
const f = (session: Session) => {
  if (session.user) {
    session.size;
    session.user.nick;
  }
};"#,
    ),
];

/// A variable that one file declares, another one changes, and a third one checks.
const FILES: &[Case] = &[
    (
        "the state",
        r#"
export const state: { user?: User | undefined } = {};
export let count: number | undefined = 1;
export const reset = () => { count = undefined };"#,
    ),
    (
        "the function",
        r#"
import { state } from "./case0";
export const logout = () => { state.user = undefined };
export const show = () => { console.log(state.user) };"#,
    ),
    (
        "the check",
        r#"
import { count, reset, state } from "./case0";
import { logout, show } from "./case1";
export const f = () => {
  if (state.user) {
    show();
    state.user.nick;
    logout();
    state.user.nick; // error
  }
  if (count !== undefined) {
    reset();
    count.toFixed(); // error
  }
};"#,
    ),
];

/// The rule about unnecessary conditions knows about the changes too, so the two never contradict each other.
const CONDITIONS: &[Case] = &[
    (
        "if",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    clearName(user);
    if (user.name !== undefined) user.name.length;
  }
};"#,
    ),
    (
        "?.",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    clearName(user);
    user.name?.length;
  }
};"#,
    ),
    (
        "??",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    clearName(user);
    return user.name ?? "";
  }
  return "";
};"#,
    ),
    (
        "&&",
        r#"
const clear = (user: User) => { user.address = undefined };
const f = (user: User) => {
  if (user.address) {
    clear(user);
    return user.address && user.address.street;
  }
  return undefined;
};"#,
    ),
    (
        "!",
        r#"
const clear = (user: User) => { user.address = undefined };
const f = (user: User) => {
  if (user.address) {
    clear(user);
    if (!user.address) return;
    user.address.street;
  }
};"#,
    ),
    (
        "a variable with the value",
        r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    clearName(user);
    const name = user.name;
    name?.length;
  }
};"#,
    ),
    (
        "the kind of an object",
        r#"
type One = { kind: "a"; text: string } | { kind: "b"; size: number };
const change = (one: One) => { one.kind = "b" };
const f = (one: One) => {
  if (one.kind === "a") {
    change(one);
    if (one.kind === "a") one.text.length;
  }
};"#,
    ),
    (
        "a variable outside",
        r#"
let current: User | undefined;
const logout = () => { current = undefined };
const f = () => {
  if (current) {
    logout();
    current?.nick;
  }
};"#,
    ),
    (
        "a flag",
        r#"
interface Job { isDone: boolean }
const finish = (job: Job) => { job.isDone = true };
const f = (job: Job) => {
  if (job.isDone) return;
  finish(job);
  if (job.isDone) console.log("done");
};"#,
    ),
    (
        "a method that sets a flag",
        r#"
class Job {
  isDone = false;
  finish() { this.isDone = true }
  f() {
    this.isDone = false;
    this.finish();
    if (this.isDone) console.log("done");
  }
}"#,
    ),
    (
        "a list that gets items",
        r#"
const fill = (list: string[]) => { list.push("a") };
const f = (list: string[]) => {
  if (list.length === 0) {
    fill(list);
    if (list.length) console.log("filled");
  }
};"#,
    ),
    (
        "a loop until something changes",
        r#"
interface Job { isDone: boolean }
const step = (job: Job) => { job.isDone = true };
const f = (job: Job) => {
  job.isDone = false;
  while (!job.isDone) step(job);
};"#,
    ),
    (
        "still unnecessary without a change",
        r#"
const clear = (user: User) => { user.address = undefined };
const f = (user: User) => {
  if (user.address) {
    read(user);
    user.address?.street; // error
    clear(user);
    user.address?.street;
  }
};"#,
    ),
    (
        "still unnecessary for another value",
        r#"
const f = (user: User, address: Address) => {
  if (user.name !== undefined) {
    clearName(user);
    address?.street; // error
    user.name?.length;
  }
};"#,
    ),
    (
        "still unnecessary the second time",
        r#"
const clear = (user: User) => { user.address = undefined };
const f = (user: User) => {
  if (user.address) {
    clear(user);
    if (user.address) {
      user.address?.street; // error
    }
  }
};"#,
    ),
];

/// What the error says, word by word.
const MESSAGES: &[(Case, &str)] = &[
    (
        (
            "a check",
            r#"
const f = (user: User) => {
  if (user.name !== undefined) {
    clearName(user);
    user.name.length;
  }
};"#,
        ),
        "`clearName(user)` (line 15) may have changed `user.name`, in `user.name = undefined` (case0.tsx:8), so the check on line 14 no longer counts. Here, `user.name` can be `string | undefined`. Check `user.name` again after the call, or save it before the call and use that: `const name = user.name`.",
    ),
    (
        (
            "an assignment",
            r#"
const f = (user: User) => {
  user.name = "Ann";
  clearName(user);
  user.name.length;
};"#,
        ),
        "`clearName(user)` (line 15) may have changed `user.name`, in `user.name = undefined` (case1.tsx:8), so what line 14 assigns no longer counts. Here, `user.name` can be `string | undefined`. Check `user.name` again after the call, or save it before the call and use that: `const name = user.name`.",
    ),
    (
        (
            "a built-in method",
            r#"
const f = (list: string[]) => {
  if (list[0] === undefined) return;
  list.shift();
  list[0].length;
};"#,
        ),
        "`list.shift()` (line 15) may have changed `list[0]`, so the check on line 14 no longer counts. Here, `list[0]` can be `string | undefined`. Check `list[0]` again after the call, or save it before the call and use that: `const saved = list[0]`.",
    ),
    (
        (
            "a variable",
            r#"
let current: User | undefined;
const logout = () => { current = undefined };
const f = () => {
  if (!current) return;
  logout();
  current.nick;
};"#,
        ),
        "`logout()` (line 17) may have changed `current`, in `current = undefined` (case3.tsx:14), so the check on line 16 no longer counts. Here, `current` can be `User | undefined`. Check `current` again after the call, or save it before the call and use that: `const saved = current`.",
    ),
    (
        (
            "the kind of an object",
            r#"
type One = { kind: "a"; text: string } | { kind: "b"; size: number };
const change = (one: One) => { one.kind = "b" };
const f = (one: One) => {
  if (one.kind !== "a") return;
  change(one);
  one.text;
};"#,
        ),
        "`change(one)` (line 17) may have changed `one.kind`, in `one.kind = \"b\"` (case4.tsx:14), so the check on line 16 no longer counts. Here, `one` can be `One`. Check `one.kind` again after the call, or read what you need from `one` before the call.",
    ),
];

#[test]
fn conditions() {
    let rules = [RULE, "no-unnecessary-condition"];
    check_together("conditions", &rules, USERS, CONDITIONS);
}

#[test]
fn does_not_find_everything() {
    check("missed", RULE, USERS, MISSED);
}

#[test]
fn files() {
    check("files", RULE, USERS, FILES);
}

#[test]
fn messages() {
    check_messages("messages", RULE, USERS, MESSAGES);
}

#[test]
fn changes() {
    check("changes", RULE, USERS, CHANGES);
}

#[test]
fn checks() {
    check("checks", RULE, USERS, CHECKS);
}

#[test]
fn kinds() {
    check("kinds", RULE, USERS, KINDS);
}

#[test]
fn places() {
    check("places", RULE, USERS, PLACES);
}

#[test]
fn around() {
    check("around", RULE, USERS, AROUND);
}

#[test]
fn classes() {
    check("classes", RULE, USERS, CLASSES);
}

#[test]
fn fixes() {
    check("fixes", RULE, USERS, FIXES);
}

#[test]
fn harmless() {
    check("harmless", RULE, USERS, HARMLESS);
}

#[test]
fn uses() {
    check("uses", RULE, USERS, USES);
}
