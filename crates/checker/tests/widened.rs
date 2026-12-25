//! Values that get a wider type, which hides something that matters to other code.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

const CONFIG: &str = r#"{ "compilerOptions": { "strict": true, "noUncheckedIndexedAccess": true, "exactOptionalPropertyTypes": true, "noImplicitReturns": true, "noImplicitOverride": true, "noFallthroughCasesInSwitch": true, "allowUnreachableCode": false, "allowUnusedLabels": false, "target": "esnext", "module": "esnext", "moduleResolution": "bundler", "jsx": "preserve", "lib": ["esnext", "dom"], "types": [] }, "include": ["*"] }"#;

/// A name, and code. A line that ends with `// error` is one that is reported.
type Case = (&'static str, &'static str);

/// Checks all cases at once, each as a file of its own.
fn check(name: &str, rule: &str, before: &str, cases: &[Case]) {
    let before = before.trim();
    let folder = std::env::temp_dir().join(format!("pure-widened-{name}-{}", std::process::id()));
    fs::create_dir_all(&folder).expect("it can be made");
    fs::write(folder.join("tsconfig.json"), CONFIG).expect("it can be written");
    let file_of = |index: usize| format!("case{index}.tsx");
    for (index, (_, code)) in cases.iter().enumerate() {
        let text = format!("{before}\n{code}\nexport {{}};\n");
        fs::write(folder.join(file_of(index)), text).expect("it can be written");
    }
    let folder = folder.canonicalize().expect("it is there");
    let folder_name = folder.to_str().expect("it is a text").replace('\\', "/");
    let typescript = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/typescript");
    let input = json!({
        "folder": folder_name,
        "typescript": typescript,
        "config": {
            "folder": folder_name,
            "settings": {},
            "check": [{ "rules": { "correctness": false, rule: true, "require-pure": false, "allowed-effects": false } }],
        },
    });
    let mut lines = String::new();
    let code = pure_checker::run(
        &["--format=sarif".to_owned()],
        &input.to_string(),
        &mut |line| {
            lines.push_str(line);
        },
    );
    fs::remove_dir_all(folder).expect("it can be removed");
    assert_ne!(code, 2, "{lines}");
    let found: Value = serde_json::from_str(&lines).expect("it is JSON");
    let problems = found["runs"][0]["results"].as_array().expect("it has some");
    let place_of = |problem: &Value| problem["locations"][0]["physicalLocation"].clone();
    let line_of = |problem: &Value| place_of(problem)["region"]["startLine"].clone();
    let first = before.lines().count() + 1;
    let mut wrong = vec![];
    for (index, (name, code)) in cases.iter().enumerate() {
        let is_here = |problem: &&Value| {
            let place = place_of(problem);
            let file = place["artifactLocation"]["uri"].as_str();
            file.is_some_and(|file| file.ends_with(&format!("/{}", file_of(index))))
        };
        let here: Vec<_> = problems.iter().filter(is_here).collect();
        let mut found: Vec<_> = here
            .iter()
            .map(|problem| line_of(problem).as_u64().unwrap_or_default() as usize)
            .collect();
        found.dedup();
        let expected: Vec<_> = code
            .lines()
            .enumerate()
            .filter(|(_, line)| line.trim_end().ends_with("// error"))
            .map(|(index, _)| index + first)
            .collect();
        if found != expected || here.iter().any(|problem| problem["ruleId"] != rule) {
            let messages: Vec<_> = here
                .iter()
                .map(|problem| {
                    format!(
                        "  {}: {} {}",
                        line_of(problem),
                        problem["ruleId"],
                        problem["message"]["text"]
                    )
                })
                .collect();
            wrong.push(format!(
                "{name}: expected lines {expected:?}\n{}",
                messages.join("\n")
            ));
        }
    }
    let count = wrong.len();
    // The checker hides the message of a panic.
    if count > 0 {
        eprintln!("{count} wrong:\n{}", wrong.join("\n\n"));
    }
    assert_eq!(count, 0);
}

const ANIMALS: &str = r#"
interface Animal { name: string }
interface Dog extends Animal { bark: () => void }
interface Person { name: string; nick?: string; age: number }
declare const dogs: Dog[];
declare const dog: Dog;
declare const animal: Animal;
declare const isOpen: boolean;
const tom = { name: "Tom" };
"#;

/// Code that puts something in a place that the caller has another type for.
const WRITES: &[Case] = &[
    (
        "a property with a symbol",
        r#"
const mark: unique symbol = Symbol("mark");
const clear = (box: { [mark]: string | undefined }) => { box[mark] = undefined };
declare const own: { [mark]: string };
clear(own); // error"#,
    ),
    (
        "a place in a tuple",
        r#"
const clear = (pair: [string | undefined, number]) => { pair[0] = undefined };
declare const own: [string, number];
clear(own); // error"#,
    ),
    (
        "a WeakMap",
        r#"
const add = (map: WeakMap<Animal, Animal>) => { map.set(tom, tom) };
declare const friends: WeakMap<Animal, Dog>;
add(friends); // error"#,
    ),
    (
        "push",
        r#"
const add = (animals: Animal[]) => { animals.push(tom) };
add(dogs); // error"#,
    ),
    (
        "push of an object that is written in place",
        r#"
function add(animals: Animal[]) { animals.push({ name: "Tom" }); }
add(dogs); // error"#,
    ),
    (
        "unshift",
        r#"
const add = (animals: Animal[]) => { animals.unshift(tom) };
add(dogs); // error"#,
    ),
    (
        "splice",
        r#"
const add = (animals: Animal[]) => { animals.splice(0, 1, tom) };
add(dogs); // error"#,
    ),
    (
        "fill",
        r#"
const add = (animals: Animal[]) => { animals.fill(tom) };
add(dogs); // error"#,
    ),
    (
        "an index",
        r#"
const add = (animals: Animal[]) => { animals[0] = tom };
add(dogs); // error"#,
    ),
    (
        "push of more",
        r#"
const add = (animals: Animal[], more: readonly Animal[]) => { animals.push(...more) };
add(dogs, [tom]); // error"#,
    ),
    (
        "taking apart into a list",
        r#"
const add = (animals: Animal[]) => { [animals[0], animals[1]] = [tom, tom] };
add(dogs); // error"#,
    ),
    (
        "a loop into a list",
        r#"
const add = (animals: Animal[], more: Animal[]) => { for (animals[0] of more) {} };
add(dogs, [tom]); // error"#,
    ),
    (
        "another function",
        r#"
const push = (list: Animal[]) => { list.push(tom) };
const add = (animals: Animal[]) => { push(animals) };
add(dogs); // error"#,
    ),
    (
        "a function that calls itself",
        r#"
const add = (animals: Animal[], count: number): void => {
  if (count > 0) { add(animals, count - 1) } else { animals.push(tom) }
};
add(dogs, 3); // error"#,
    ),
    (
        "another name",
        r#"
const add = (animals: Animal[]) => { const same = animals; same.push(tom) };
add(dogs); // error"#,
    ),
    (
        "a name that gets it later",
        r#"
const add = (animals: Animal[]) => { let same: Animal[] = []; same = animals; same.push(tom) };
add(dogs); // error"#,
    ),
    (
        "one of two lists",
        r#"
const add = (animals: Animal[]) => { (isOpen ? animals : []).push(tom) };
add(dogs); // error"#,
    ),
    (
        "a chain",
        r#"
const add = (animals: Animal[]) => { animals.reverse().push(tom) };
add(dogs); // error"#,
    ),
    (
        "a callback that runs",
        r#"
const add = (animals: Animal[]) => { [1, 2].forEach(() => animals.push(tom)) };
add(dogs); // error"#,
    ),
    (
        "a function that runs later",
        r#"
const later = (animals: Animal[]) => () => { animals.push(tom) };
later(dogs); // error"#,
    ),
    (
        "the list that a callback gets",
        r#"
const add = (animals: Animal[]) => { animals.forEach((_, index, all) => { all[index] = tom }) };
add(dogs); // error"#,
    ),
    (
        "a list in an object",
        r#"
const add = (zoo: { animals: Animal[] }) => { zoo.animals.push(tom) };
declare const zoo: { animals: Dog[] };
add(zoo); // error"#,
    ),
    (
        "a list in an object that is written in place",
        r#"
const add = (zoo: { animals: Animal[] }) => { zoo.animals.push(tom) };
add({ animals: dogs }); // error"#,
    ),
    (
        "a short property",
        r#"
const add = (zoo: { dogs: Animal[] }) => { zoo.dogs.push(tom) };
add({ dogs }); // error"#,
    ),
    (
        "a pattern",
        r#"
const add = ({ animals }: { animals: Animal[] }) => { animals.push(tom) };
add({ animals: dogs }); // error"#,
    ),
    (
        "a pattern with another name in a pattern",
        r#"
const add = ({ zoo: { animals: all } }: { zoo: { animals: Animal[] } }) => { all.push(tom) };
add({ zoo: { animals: dogs } }); // error"#,
    ),
    (
        "a pattern in the function",
        r#"
const add = (zoo: { animals: Animal[] }) => { const { animals } = zoo; animals.push(tom) };
add({ animals: dogs }); // error"#,
    ),
    (
        "an object around it in the function",
        r#"
const push = ({ list }: { list: Animal[] }) => { list.push(tom) };
const add = (animals: Animal[]) => { push({ list: animals }) };
add(dogs); // error"#,
    ),
    (
        "a list of lists",
        r#"
const add = (groups: Animal[][]) => { for (const group of groups) group.push(tom) };
add([dogs]); // error"#,
    ),
    (
        "a list of lists with a callback",
        r#"
const add = (groups: Animal[][]) => { groups.map((group) => group.push(tom)) };
add([dogs]); // error"#,
    ),
    (
        "a list of lists with a callback that has a name",
        r#"
const push = (group: Animal[]) => { group.push(tom) };
const add = (groups: Animal[][]) => { groups.forEach(push) };
add([dogs]); // error"#,
    ),
    (
        "what is inside of a copy",
        r#"
const add = (groups: Animal[][]) => { const copy = [...groups]; copy[0]?.push(tom) };
add([dogs]); // error"#,
    ),
    (
        "a copy that shares what is inside",
        r#"
const rename = (people: { name: string | number }[]) => { for (const each of people) each.name = 1 };
declare const people: { name: string }[];
rename([...people]); // error"#,
    ),
    (
        "a property",
        r#"
const clear = (person: { name: string | undefined }) => { person.name = undefined };
declare const person: Person;
clear(person); // error"#,
    ),
    (
        "a property by its name as a text",
        r#"
const clear = (person: { name: string | undefined }) => { person["name"] = undefined };
declare const person: Person;
clear(person); // error"#,
    ),
    (
        "a property under any name",
        r#"
const set = (box: Record<string, string | number>, key: string) => { box[key] = 1 };
declare const names: { a: string; b: string };
type Names = { a: string; b: string };
const same: Names = names;
set(names, "a"); // error"#,
    ),
    (
        "an optional property",
        r#"
const clear = (person: { nick?: string }) => { delete person.nick };
declare const person: { nick: string };
clear(person); // error"#,
    ),
    (
        "a counter of only some numbers",
        r#"
const next = (box: { count: number }) => { box.count += 1 };
declare const box: { count: 1 | 2 };
next(box); // error"#,
    ),
    (
        "a counter with ++",
        r#"
const next = (box: { count: number }) => { box.count++ };
declare const box: { count: 1 | 2 };
next(box); // error"#,
    ),
    (
        "a union",
        r#"
const set = (box: { kind: "a" | "b" }) => { box.kind = "b" };
declare const box: { kind: "a" };
set(box); // error"#,
    ),
    (
        "Object.assign",
        r#"
const clear = (person: { name: string | number }) => { Object.assign(person, { name: 1 }) };
declare const person: Person;
clear(person); // error"#,
    ),
    (
        "a Map",
        r#"
const add = (animals: Map<string, Animal>) => { animals.set("tom", tom) };
declare const known: Map<string, Dog>;
add(known); // error"#,
    ),
    (
        "inside of a Map",
        r#"
const add = (animals: Map<string, Animal[]>) => { animals.get("a")?.push(tom) };
declare const known: Map<string, Dog[]>;
add(known); // error"#,
    ),
    (
        "the values of a Map in a loop",
        r#"
const add = (animals: Map<string, Animal[]>) => { for (const [, list] of animals) list.push(tom) };
declare const known: Map<string, Dog[]>;
add(known); // error"#,
    ),
    (
        "a Set",
        r#"
const add = (animals: Set<Animal>) => { animals.add(tom) };
declare const known: Set<Dog>;
add(known); // error"#,
    ),
    (
        "a method",
        r#"
class Zoo { add(animals: Animal[]) { animals.push(tom) } }
new Zoo().add(dogs); // error"#,
    ),
    (
        "a method that calls another",
        r#"
class Zoo {
  add(animals: Animal[]) { this.push(animals) }
  push(animals: Animal[]) { animals.push(tom) }
}
new Zoo().add(dogs); // error"#,
    ),
    (
        "a constructor",
        r#"
class Zoo { constructor(animals: Animal[]) { animals.push(tom) } }
new Zoo(dogs); // error"#,
    ),
    (
        "a method of an object",
        r#"
const zoo = { add: (animals: Animal[]) => { animals.push(tom) } };
zoo.add(dogs); // error"#,
    ),
    (
        "the second argument",
        r#"
const add = (count: number, animals: Animal[]) => { animals.push(tom); return count };
add(1, dogs); // error"#,
    ),
    (
        "only the wrong one of two arguments",
        r#"
const move = (from: Animal[], to: Animal[]) => { to.push(...from) };
const animals: Animal[] = [];
move(dogs, animals);
move(animals, dogs); // error"#,
    ),
    (
        "a rest parameter",
        r#"
const add = (...groups: Animal[][]) => { for (const group of groups) group.push(tom) };
add([], dogs); // error"#,
    ),
    (
        "an optional parameter",
        r#"
const add = (animals?: Animal[]) => { animals?.push(tom) };
add(dogs); // error"#,
    ),
    (
        "a parameter with a default",
        r#"
const add = (animals: Animal[] = []) => { animals.push(tom) };
add(dogs); // error"#,
    ),
    (
        "a type parameter that gets the wider type",
        r#"
const add = <T,>(list: T[], item: T) => { list.push(item) };
add<Animal>(dogs, tom); // error"#,
    ),
    (
        "a type parameter with a constraint",
        r#"
const add = <T extends Animal[]>(list: T) => { list.push(tom) };
add<Animal[]>(dogs); // error"#,
    ),
    (
        "a list that is one of two",
        r#"
const add = (animals: Animal[]) => { animals.push(tom) };
add(isOpen ? dogs : []); // error"#,
    ),
    (
        "a list with a fallback",
        r#"
const add = (animals: Animal[]) => { animals.push(tom) };
declare const some: Dog[] | undefined;
add(some ?? []); // error"#,
    ),
    (
        "a variable that is used after it",
        r#"
const add = (animals: Animal[]) => { animals.push(tom) };
const own = [dog];
add(own); // error
own[0]?.bark();"#,
    ),
    (
        "more items in a tuple",
        r#"
const add = (list: number[]) => { list.push(3) };
declare const pair: [number, number];
add(pair); // error"#,
    ),
    (
        "fewer items in a tuple",
        r#"
const take = (list: number[]) => list.pop();
declare const pair: [number, number];
take(pair); // error"#,
    ),
    (
        "the length of a tuple",
        r#"
const clear = (list: number[]) => { list.length = 0 };
declare const pair: [number, number];
clear(pair); // error"#,
    ),
    (
        "another order in a tuple",
        r#"
const turn = (list: (string | number)[]) => { list.reverse() };
declare const pair: [string, number];
turn(pair); // error"#,
    ),
    (
        "an assertion on the way",
        r#"
const add = (animals: readonly Animal[]) => { (animals as Animal[]).push(tom) };
add(dogs); // error"#,
    ),
    (
        "a readonly property that something else changes",
        r#"
const set = (box: { name: string | number }) => { box.name = 1 };
const pass = (box: { readonly name: string | number }) => { set(box) };
declare const box: { name: string };
pass(box); // error"#,
    ),
    (
        "a tag of a template",
        r#"
const tag = (_: TemplateStringsArray, animals: Animal[]) => { animals.push(tom) };
tag`${dogs}`; // error"#,
    ),
    (
        "a type assertion around the argument",
        r#"
const add = (animals: Animal[]) => { animals.push(tom) };
add((dogs)); // error"#,
    ),
    (
        "a component",
        r#"
declare global { namespace JSX { interface Element { a: 1 } interface ElementAttributesProperty { props: object } } }
const Zoo = ({ animals }: { animals: Animal[] }): JSX.Element => { animals.push(tom); return null! };
export const a = <Zoo animals={dogs} />; // error"#,
    ),
];

/// The same mistake without a call.
const VARIABLES: &[Case] = &[
    (
        "a variable",
        r#"
const animals: Animal[] = dogs; // error
animals.push(tom);"#,
    ),
    (
        "a variable that a function changes",
        r#"
const animals: Animal[] = dogs; // error
const add = () => { animals.push(tom) };
add();"#,
    ),
    (
        "a variable in a function",
        r#"
export const run = (own: Dog[]) => {
  const animals: Animal[] = own; // error
  animals.push(tom);
  return own;
};"#,
    ),
    (
        "a variable that is passed on",
        r#"
const add = (list: Animal[]) => { list.push(tom) };
const animals: Animal[] = dogs; // error
add(animals);"#,
    ),
    (
        "a variable for an object",
        r#"
declare const person: Person;
const box: { name: string | undefined } = person; // error
box.name = undefined;"#,
    ),
    (
        "a pattern with a type",
        r#"
declare const zoo: { animals: Dog[] };
const { animals }: { animals: Animal[] } = zoo; // error
animals.push(tom);"#,
    ),
    (
        "a variable that gets it later",
        r#"
let animals: Animal[] = [];
animals.push(tom);
animals = dogs; // error"#,
    ),
    (
        "a variable that is only read",
        r#"
const animals: Animal[] = dogs;
export const count = animals.length + animals.map((each) => each.name).length;"#,
    ),
    (
        "a variable for a new list",
        r#"
const animals: Animal[] = [dog];
animals.push(tom);"#,
    ),
    (
        "a variable for a copy",
        r#"
const animals: Animal[] = [...dogs];
animals.push(tom);"#,
    ),
    (
        "a variable without a type",
        r#"
const same = dogs;
same.push(dog);"#,
    ),
];

/// Functions that nothing is known about.
const UNKNOWN: &[Case] = &[
    (
        "a declared function",
        r#"
declare const add: (animals: Animal[]) => void;
add(dogs); // error"#,
    ),
    (
        "a function that is passed in",
        r#"
const run = (animals: Animal[], use: (animals: Animal[]) => void) => { use(animals) };
run(dogs, () => {}); // error"#,
    ),
    (
        "a method of an interface",
        r#"
interface Store { save(animals: Animal[]): void }
declare const store: Store;
store.save(dogs); // error"#,
    ),
    // Nearly all of these only read, and hardly any type tells it, so they are not reported.
    (
        "an object",
        r#"
declare const reset: (person: { name: string | undefined }) => void;
declare const person: Person;
reset(person);"#,
    ),
    (
        "a list in an object",
        r#"
declare const save: (zoo: { animals: Animal[] }) => void;
save({ animals: dogs }); // error"#,
    ),
    (
        "a type that is readonly",
        r#"
declare const show: (animals: readonly Animal[]) => void;
show(dogs);"#,
    ),
    (
        "a type that is ReadonlyArray",
        r#"
declare const show: (animals: ReadonlyArray<Animal>) => void;
show(dogs);"#,
    ),
    (
        "a readonly property",
        r#"
declare const show: (person: { readonly name: string | undefined }) => void;
declare const person: Person;
show(person);"#,
    ),
    (
        "a ReadonlyMap",
        r#"
declare const show: (animals: ReadonlyMap<string, Animal>) => void;
declare const known: Map<string, Dog>;
show(known);"#,
    ),
    (
        "the same type",
        r#"
declare const add: (animals: Dog[]) => void;
add(dogs);"#,
    ),
    (
        "an object that only has more properties",
        r#"
declare const rename: (animal: Animal) => void;
rename(dog);"#,
    ),
    (
        "a new list",
        r#"
declare const add: (animals: Animal[]) => void;
add([dog]);
add([...dogs]);
add(dogs.filter((each) => each.name !== ""));"#,
    ),
    (
        "any and unknown",
        r#"
declare const log: (...values: unknown[]) => void;
declare const save: (value: any) => void;
log(dogs, dog);
save(dogs);
console.log(dogs);
JSON.stringify(dogs);"#,
    ),
    (
        "a type parameter",
        r#"
declare const add: <T>(list: T[]) => void;
add(dogs);"#,
    ),
    (
        "an element of the browser",
        r#"
declare const show: (node: Node) => void;
declare const button: HTMLButtonElement;
show(button);"#,
    ),
    (
        "a parameter with a tag",
        r#"
const run = (
  animals: Animal[],
  /** @noMutation */
  use: (animals: Animal[]) => void,
) => { use(animals) };
run(dogs, () => {});"#,
    ),
];

/// Ordinary code.
const FINE: &[Case] = &[
    (
        "a place that is accepted with a comment",
        r#"
const add = (animals: Animal[]) => { animals.push(tom) };
// pure-program-ignore no-unsafe-mutation: this list may have cats.
add(dogs);"#,
    ),
    (
        "a symbol that the own type does not show",
        r#"
const mark: unique symbol = Symbol("mark");
const add = (animal: Animal & { [mark]?: boolean }) => { animal[mark] = true };
add(dog);"#,
    ),
    (
        "a place in a tuple",
        r#"
type Lane = [name: string, count: number, later: string[] | undefined];
type Result = [name: string, count: number, later: undefined];
const add = (lane: Lane) => { lane[1] = 2; lane[1]++; };
declare const result: Result;
add(result);"#,
    ),
    (
        "a union that tells its parts apart",
        r#"
type State = { is: "on"; since: number } | { is: "off" };
const stop = (state: State | undefined) => { if (state) Object.assign(state, { is: "off" }) };
declare const state: State;
stop(state);
const turn = (state: State | undefined, is: "on" | "off") => { if (state) state.is = is as "on" };
turn(state, "off");"#,
    ),
    (
        "a WeakMap that takes the same",
        r#"
const add = (map: WeakMap<Animal, string>) => { map.set(tom, "") };
declare const names: Map<Animal, string>;
add(names);"#,
    ),
    (
        "reading",
        r#"
const names = (animals: Animal[]) => animals.map((animal) => animal.name);
names(dogs);"#,
    ),
    (
        "reading in a loop",
        r#"
const count = (animals: Animal[]) => { let sum = 0; for (const animal of animals) sum += animal.name.length; return sum };
count(dogs);"#,
    ),
    (
        "reading in another function",
        r#"
const first = (animals: Animal[]) => animals[0]?.name;
const show = (animals: Animal[]) => first(animals);
show(dogs);"#,
    ),
    (
        "reading in a function that calls itself",
        r#"
interface Tree { name: string | number; children: Tree[] }
interface Named { name: string; children: Named[] }
const count = (tree: Tree): number => tree.children.reduce((sum, child) => sum + count(child), 1);
declare const tree: Named;
count(tree);"#,
    ),
    (
        "sorting",
        r#"
const sort = (animals: Animal[]) => { animals.sort((a, b) => a.name.localeCompare(b.name)) };
sort(dogs);"#,
    ),
    (
        "reverse and removing",
        r#"
const shrink = (animals: Animal[]) => { animals.reverse(); animals.pop(); animals.shift(); animals.splice(0, 1); animals.length = 0 };
shrink(dogs);"#,
    ),
    (
        "swapping",
        r#"
const swap = (animals: Animal[], i: number, j: number) => {
  const old = animals[i]!;
  animals[i] = animals[j]!;
  animals[j] = old;
};
swap(dogs, 0, 1);"#,
    ),
    (
        "swapping with a pattern",
        r#"
const swap = (animals: Animal[], i: number, j: number) => { [animals[i], animals[j]] = [animals[j]!, animals[i]!] };
swap(dogs, 0, 1);"#,
    ),
    (
        "moving an item",
        r#"
const move = (animals: Animal[]) => { animals.push(animals.shift()!); animals.unshift(animals.splice(1, 1)[0]!) };
move(dogs);"#,
    ),
    (
        "changing a copy",
        r#"
const add = (animals: Animal[]) => { const copy = [...animals]; copy.push(tom); return copy };
add(dogs);"#,
    ),
    (
        "changing a slice",
        r#"
const add = (animals: Animal[]) => { const copy = animals.slice(); copy.push(tom); return copy };
add(dogs);"#,
    ),
    (
        "changing what a method made",
        r#"
const add = (animals: Animal[]) => { const some = animals.filter((each) => each.name); some[0] = tom; return some };
add(dogs);"#,
    ),
    (
        "changing a copy from Array.from",
        r#"
const add = (animals: Animal[]) => { const copy = Array.from(animals); copy.push(tom); return copy };
add(dogs);"#,
    ),
    (
        "concat",
        r#"
const add = (animals: Animal[]) => animals.concat([tom]);
add(dogs);"#,
    ),
    (
        "changing the copy of an object",
        r#"
const clear = (person: { name: string | undefined }) => { const copy = { ...person }; copy.name = undefined; return copy };
declare const person: Person;
clear(person);"#,
    ),
    (
        "a new list",
        r#"
const add = (animals: Animal[]) => { animals.push(tom); return animals };
add([dog]);
add([]);
add([...dogs]);
add(dogs.slice());
add(dogs.filter((each) => each.name !== ""));
add(Array.from(dogs));"#,
    ),
    (
        "a new object",
        r#"
const clear = (person: { name: string | undefined }) => { person.name = undefined };
declare const person: Person;
clear({ name: "Ann" });
clear({ ...person });"#,
    ),
    (
        "a variable that nothing else uses",
        r#"
const add = (animals: Animal[]) => { animals.push(tom); return animals };
const own = [dog];
export const all = add(own);"#,
    ),
    (
        "the same type",
        r#"
const add = (list: Dog[]) => { list.push(dog) };
add(dogs);"#,
    ),
    (
        "a type parameter",
        r#"
const add = <T,>(list: T[], item: T) => { list.push(item) };
add(dogs, dog);"#,
    ),
    (
        "a type parameter with a constraint",
        r#"
const repeat = <T extends Animal>(list: T[]) => { const first = list[0]; if (first) list.push(first) };
repeat(dogs);"#,
    ),
    (
        "a property that fits",
        r#"
const rename = (animal: Animal) => { animal.name = "Rex" };
rename(dog);"#,
    ),
    (
        "a value that fits, though the type is wider",
        r#"
const rename = (person: { name: string | undefined }) => { person.name = "Ann" };
declare const person: Person;
rename(person);"#,
    ),
    (
        "another property",
        r#"
const grow = (person: { name: string | undefined; age: number }) => { person.age += 1 };
declare const person: Person;
grow(person);"#,
    ),
    (
        "a property that the own type does not have",
        r#"
const mark = (person: { name: string; seen?: boolean }) => { person.seen = true };
declare const person: { name: string };
mark(person);"#,
    ),
    (
        "changing something else",
        r#"
const known: Animal[] = [];
const add = (animals: Animal[]) => { known.push(...animals) };
add(dogs);"#,
    ),
    (
        "a parameter with the name of another list",
        r#"
const add = (animals: Animal[]) => { const run = (animals: Animal[]) => { animals.push(tom) }; run([]); return animals.length };
add(dogs);"#,
    ),
    (
        "texts and numbers",
        r#"
const show = (text: string | number) => { let next = text; next = 1; return next };
show("a");"#,
    ),
    (
        "functions",
        r#"
const run = (act: (dog: Dog) => void) => { act(dog) };
run((animal: Animal) => { animal.name = "a" });
const rename = (animal: Animal) => { animal.name = "a" };
run(rename);"#,
    ),
    (
        "a variable for one of several kinds",
        r#"
type State = { kind: "a"; list: string[] } | { kind: "b" };
const reset = (state: { current: State }) => { state.current = { kind: "b" } };
const state: { current: State } = { current: { kind: "a", list: [] } };
reset(state);
if (state.current.kind === "a") reset(state);"#,
    ),
    (
        "a narrowed variable",
        r#"
type State = { kind: "a" | "b" } | { kind: "c"; count: number };
const set = (state: State) => { state.kind = state.kind };
declare let state: State;
if (state.kind === "a") set(state);"#,
    ),
    (
        "null and undefined",
        r#"
const add = (animals: Animal[] | undefined) => { animals?.push(tom) };
declare const animals: Animal[];
add(animals);
add(undefined);"#,
    ),
    (
        "a Map that is read",
        r#"
const names = (animals: Map<string, Animal>) => [...animals.values()].map((each) => each.name);
declare const known: Map<string, Dog>;
names(known);"#,
    ),
    (
        "a Map that loses something",
        r#"
const clear = (animals: Map<string, Animal>) => { animals.delete("a"); animals.clear() };
declare const known: Map<string, Dog>;
clear(known);"#,
    ),
    (
        "a tuple that is read",
        r#"
const sum = (list: number[]) => list.reduce((a, b) => a + b, 0);
declare const pair: [number, number];
sum(pair);"#,
    ),
    (
        "a tuple with items of one type, in another order",
        r#"
const sort = (list: number[]) => { list.sort() };
declare const pair: [number, number];
sort(pair);"#,
    ),
    (
        "a list that holds any",
        r#"
const add = (animals: Animal[]) => { animals.push(tom) };
declare const data: any[];
add(data);"#,
    ),
    (
        "replacing a list in an object that is written in place",
        r#"
const reset = (zoo: { animals: Animal[] }) => { zoo.animals = [tom] };
reset({ animals: dogs });"#,
    ),
    (
        "a callback that only reads",
        r#"
const each = (animals: Animal[], use: (animal: Animal) => void) => { animals.forEach(use) };
each(dogs, (animal) => { animal.name });"#,
    ),
    (
        "functions of the language",
        r#"
Math.max(...dogs.map((each) => each.name.length));
new Set(dogs);
new Map(dogs.map((each) => [each.name, each]));
Object.keys(dog);
Object.freeze(dogs);
Promise.all(dogs);
structuredClone(dogs);"#,
    ),
];

const OPTIONS: &str = r#"
interface Options { name: string }
interface Input { name: string; retries: string }
declare const input: Input;
declare const options: Options;
declare const isOpen: boolean;
const defaults = { name: "Tom", retries: 3 };
"#;

/// A spread that copies a hidden property over an earlier one.
const SPREADS: &[Case] = &[
    (
        "an object with a type of the browser",
        r#"
const request = (options: { method?: string }) => ({ cache: "none", ...options });
declare const init: RequestInit;
request(init); // error"#,
    ),
    (
        "a property of an own error",
        r#"
class Failure extends Error { code = 1 }
const describe = (cause: object) => ({ code: 0, message: "none", ...cause });
describe(new Failure()); // error"#,
    ),
    (
        "a call",
        r#"
const configure = (options: Options) => ({ ...defaults, ...options });
configure(input); // error"#,
    ),
    (
        "a property from before",
        r#"
const configure = (options: Options) => ({ retries: 3, ...options });
configure(input); // error"#,
    ),
    (
        "a short property from before",
        r#"
const configure = (options: Options, retries: number) => ({ retries, ...options });
configure(input, 3); // error"#,
    ),
    (
        "a method from before",
        r#"
const configure = (options: Options) => ({ retries() { return 3 }, ...options });
configure(input); // error"#,
    ),
    (
        "optional options",
        r#"
const configure = (options: { name?: string }) => ({ ...defaults, ...options });
configure(input); // error"#,
    ),
    (
        "a hidden property of the same type",
        r#"
const configure = (options: Options) => ({ ...defaults, ...options });
declare const other: { name: string; retries: number };
configure(other); // error"#,
    ),
    (
        "an optional hidden property",
        r#"
const configure = (options: Options) => ({ ...defaults, ...options });
declare const other: { name: string; retries?: string };
configure(other); // error"#,
    ),
    (
        "a variable",
        r#"
const some: Options = input; // error
export const config = { ...defaults, ...some };"#,
    ),
    (
        "a variable that gets it later",
        r#"
let some: Options = { name: "" };
some = input; // error
export const config = { ...defaults, ...some };"#,
    ),
    (
        "a variable in a function",
        r#"
export const run = (own: Input) => {
  const some: Options = own; // error
  return { ...defaults, ...some };
};"#,
    ),
    (
        "a variable that a function uses later",
        r#"
const some: Options = input; // error
export const make = () => ({ ...defaults, ...some });"#,
    ),
    (
        "a variable that is passed on",
        r#"
const configure = (options: Options) => ({ ...defaults, ...options });
const some: Options = input; // error
configure(some);"#,
    ),
    (
        "a variable that is created with more",
        r#"
const own = { name: "Ann", retries: "many" };
const some: Options = own; // error
export const config = { ...defaults, ...some, own };"#,
    ),
    (
        "another function",
        r#"
const merge = (options: Options) => ({ ...defaults, ...options });
const configure = (options: Options) => merge(options);
configure(input); // error"#,
    ),
    (
        "another name",
        r#"
const configure = (options: Options) => { const same = options; return { ...defaults, ...same } };
configure(input); // error"#,
    ),
    (
        "a fallback",
        r#"
const configure = (options?: Options) => ({ ...defaults, ...(options ?? {}) });
configure(input); // error"#,
    ),
    (
        "a condition",
        r#"
const configure = (options: Options) => ({ ...defaults, ...(isOpen ? options : {}) });
configure(input); // error"#,
    ),
    (
        "a condition with &&",
        r#"
const configure = (options: Options) => ({ ...defaults, ...(isOpen && options) });
configure(input); // error"#,
    ),
    (
        "a default",
        r#"
const configure = (options: Options = { name: "a" }) => ({ ...defaults, ...options });
configure(input); // error"#,
    ),
    (
        "a copy of the options",
        r#"
const configure = (options: Options) => { const copy = { ...options }; return { ...defaults, ...copy } };
configure(input); // error"#,
    ),
    (
        "what is left of the options",
        r#"
const configure = ({ name, ...rest }: Options) => ({ ...defaults, title: name, ...rest });
configure(input); // error"#,
    ),
    (
        "options inside of an object",
        r#"
const configure = (settings: { options: Options }) => ({ ...defaults, ...settings.options });
declare const settings: { options: Input };
configure(settings); // error"#,
    ),
    (
        "options in an object that is written in place",
        r#"
const configure = (settings: { options: Options }) => ({ ...defaults, ...settings.options });
configure({ options: input }); // error"#,
    ),
    (
        "options from a pattern",
        r#"
const configure = ({ options }: { options: Options }) => ({ ...defaults, ...options });
configure({ options: input }); // error"#,
    ),
    (
        "a copy that is passed",
        r#"
const configure = (options: Options) => ({ ...defaults, ...options });
configure({ ...input }); // error"#,
    ),
    (
        "a copy with another value that is passed",
        r#"
const configure = (options: Options) => ({ ...defaults, ...options });
configure({ ...input, name: "Bo" }); // error"#,
    ),
    (
        "each item of a list",
        r#"
const all = (list: Options[]) => list.map((options) => ({ ...defaults, ...options }));
declare const inputs: Input[];
all(inputs); // error"#,
    ),
    (
        "each item in a loop",
        r#"
const all = (list: Options[]) => { const made = []; for (const each of list) made.push({ ...defaults, ...each }); return made };
declare const inputs: Input[];
all(inputs); // error"#,
    ),
    (
        "one item of a list that is written in place",
        r#"
const first = (list: Options[]) => ({ ...defaults, ...list[0] });
first([options, input]); // error"#,
    ),
    (
        "Object.assign",
        r#"
const configure = (options: Options) => Object.assign({}, defaults, options);
configure(input); // error"#,
    ),
    (
        "Object.assign to something with the property",
        r#"
const configure = (options: Options) => Object.assign({ retries: 3 }, options);
configure(input); // error"#,
    ),
    (
        "a rest of the arguments",
        r#"
const configure = (...all: Options[]) => ({ ...defaults, ...all[0] });
configure(input); // error"#,
    ),
    (
        "a method",
        r#"
class Client { config; constructor(options: Options) { this.config = { ...defaults, ...options } } }
new Client(input); // error"#,
    ),
    (
        "a type parameter that hides it",
        r#"
const configure = <T extends Options>(options: T) => ({ ...defaults, ...options });
configure<Options>(input); // error"#,
    ),
    (
        "a spread in JSX",
        r#"
declare global { namespace JSX { interface Element { a: 1 } interface ElementAttributesProperty { props: object } interface IntrinsicElements { button: { title?: string; type?: string } } } }
interface ButtonProps { title: string }
const Button = (props: ButtonProps) => <button type="button" {...props} />;
declare const wide: { title: string; type: string };
export const a = <Button {...wide} />; // error"#,
    ),
    (
        "props in JSX",
        r#"
declare global { namespace JSX { interface Element { a: 1 } interface ElementAttributesProperty { props: object } interface IntrinsicElements { button: { title?: string; type?: string } } } }
const Button = ({ inner }: { inner: { title: string } }) => <button type="button" {...inner} />;
declare const wide: { title: string; type: string };
export const a = <Button inner={wide} />; // error"#,
    ),
];

/// Ordinary spreads.
const FINE_SPREADS: &[Case] = &[
    (
        "what an error hides from spreads",
        r#"
const describe = (cause: object) => ({ message: "none", name: "none", ...cause });
describe(new Error("no"));"#,
    ),
    (
        "what an element gets from its class",
        r#"
const describe = (node: object) => ({ id: "none", ...node });
describe(document.body);"#,
    ),
    (
        "an object that is written in place",
        r#"
const configure = (options: { name?: string }) => ({ ...defaults, ...options });
configure({ name: "Ann" });
configure({});"#,
    ),
    (
        "a variable with nothing more",
        r#"
const configure = (options: Options) => ({ ...defaults, ...options });
const own = { name: "Ann" };
configure(own);
configure(options);
export { own };"#,
    ),
    (
        "the type shows it",
        r#"
const configure = (options: { name: string; retries: string }) => ({ ...defaults, ...options });
configure(input);"#,
    ),
    (
        "the type shows that it can be there",
        r#"
const configure = (options: { name: string; retries?: string }) => ({ ...defaults, ...options });
configure(input);"#,
    ),
    (
        "a hidden property that nothing else has",
        r#"
const configure = (options: Options) => ({ title: "a", ...options });
configure(input);"#,
    ),
    (
        "a spread that comes first",
        r#"
const configure = (options: Options) => ({ ...options, ...defaults });
configure(input);"#,
    ),
    (
        "only a spread",
        r#"
const configure = (options: Options) => ({ ...options });
configure(input);"#,
    ),
    (
        "a property that comes after it",
        r#"
const configure = (options: Options) => ({ ...defaults, ...options, retries: 3 });
configure(input);"#,
    ),
    (
        "picking the properties",
        r#"
const configure = (options: Options) => ({ ...defaults, name: options.name });
configure(input);"#,
    ),
    (
        "picking with a pattern",
        r#"
const configure = ({ name }: Options) => ({ ...defaults, name });
configure(input);"#,
    ),
    (
        "a type parameter that shows it",
        r#"
const configure = <T extends Options>(options: T) => ({ ...defaults, ...options });
configure(input);"#,
    ),
    (
        "no spread",
        r#"
const greet = (options: Options) => `Hello ${options.name}`;
greet(input);"#,
    ),
    (
        "a spread of something else",
        r#"
const configure = (options: Options, more: { retries: number }) => ({ ...defaults, ...more, title: options.name });
configure(input, { retries: 1 });"#,
    ),
    (
        "a spread of a part without hidden properties",
        r#"
const configure = (settings: { options: Options }) => ({ ...defaults, ...settings.options });
declare const settings: { options: Options; retries: string };
configure(settings);"#,
    ),
    (
        "a spread in a list",
        r#"
const all = (list: Options[]) => [options, ...list];
declare const inputs: Input[];
all(inputs);"#,
    ),
    (
        "a method of a class",
        r#"
class Named { name = "a"; retries() { return 1 } }
const configure = (options: Options) => ({ ...defaults, ...options });
configure(new Named());"#,
    ),
    (
        "a function with what the class has",
        r#"
const configure = (options: Options) => ({ toString: () => "a", ...options });
configure(options);"#,
    ),
    (
        "updating a state",
        r#"
interface State { name: string; count: number }
const rename = (state: State, name: string): State => ({ ...state, name });
declare const state: State;
rename(state, "a");"#,
    ),
    (
        "updating a state with a part of it",
        r#"
interface State { name: string; count: number }
const update = (state: State, change: Partial<State>): State => ({ ...state, ...change });
declare const state: State;
update(state, { name: "a" });
update(state, state);"#,
    ),
    (
        "any",
        r#"
const configure = (options: any) => ({ ...defaults, ...options });
configure(input);
declare const data: any;
const strict = (options: Options) => ({ ...defaults, ...options });
strict(data);"#,
    ),
    (
        "the same variable",
        r#"
const some: Input = input;
export const config = { ...defaults, ...some };"#,
    ),
    (
        "a variable without a spread",
        r#"
const some: Options = input;
export const name = some.name;"#,
    ),
    (
        "a picked property as a variable",
        r#"
const some: Options = { name: input.name };
export const config = { ...defaults, ...some };"#,
    ),
    (
        "props in JSX",
        r#"
declare global { namespace JSX { interface Element { a: 1 } interface ElementAttributesProperty { props: object } interface IntrinsicElements { button: { title?: string; type?: string; children?: string } } } }
interface ButtonProps { title: string; type?: string }
const Button = (props: ButtonProps) => <button type="button" {...props} />;
export const a = <Button title="a" />;
declare const wide: { title: string; type: string };
export const b = <Button {...wide} />;
const Fixed = ({ title, ...rest }: ButtonProps) => <button {...rest} type="button">{title}</button>;
export const c = <Fixed {...wide} />;"#,
    ),
    (
        "a function that nothing is known about",
        r#"
declare const configure: (options: Options) => void;
configure(input);"#,
    ),
    (
        "an optional value after it",
        r#"
const configure = (options: Options | undefined) => ({ ...defaults, ...options });
configure(undefined);
configure(options);"#,
    ),
];

/// What is known to be missed, so that a change of that is noticed.
const MISSED: &[Case] = &[
    (
        "a list that is kept and changed later",
        r#"
class Zoo {
  animals: Animal[] = [];
  keep(animals: Animal[]) { this.animals = animals }
  add() { this.animals.push(tom) }
}
new Zoo().keep(dogs);"#,
    ),
    (
        "a list that is given back",
        r#"
const same = (animals: Animal[]) => animals;
same(dogs).push(tom);"#,
    ),
    (
        "a list that is put in another one",
        r#"
const groups: Animal[][] = [];
groups.push(dogs);
groups[0]?.push(tom);"#,
    ),
    (
        "a return type",
        r#"
const all = (): Animal[] => dogs;
all().push(tom);"#,
    ),
];

const MISSED_SPREADS: &[Case] = &[
    (
        "something that was hidden before",
        r#"
declare const load: () => Options;
const configure = (options: Options) => ({ ...defaults, ...options });
configure(load());"#,
    ),
    (
        "a return type",
        r#"
const load = (): Options => input;
export const config = { ...defaults, ...load() };"#,
    ),
    (
        "a copy that is spread by the caller",
        r#"
const copy = (options: Options) => ({ ...options });
export const config = { ...defaults, ...copy(input) };"#,
    ),
];

#[test]
fn finds_spreads_that_copy_hidden_properties() {
    check("spreads", "no-unsafe-spread", OPTIONS, SPREADS);
}

#[test]
fn accepts_ordinary_spreads() {
    check("fine-spreads", "no-unsafe-spread", OPTIONS, FINE_SPREADS);
}

#[test]
fn does_not_find_everything() {
    check("missed", "no-unsafe-mutation", ANIMALS, MISSED);
    check(
        "missed-spreads",
        "no-unsafe-spread",
        OPTIONS,
        MISSED_SPREADS,
    );
}

#[test]
fn finds_writes_to_wider_types() {
    check("writes", "no-unsafe-mutation", ANIMALS, WRITES);
}

#[test]
fn finds_variables_with_a_wider_type() {
    check("variables", "no-unsafe-mutation", ANIMALS, VARIABLES);
}

#[test]
fn reports_what_it_cannot_follow_only_where_the_type_allows_a_mistake() {
    check("unknown", "no-unsafe-mutation", ANIMALS, UNKNOWN);
}

#[test]
fn accepts_ordinary_code() {
    check("fine", "no-unsafe-mutation", ANIMALS, FINE);
}
