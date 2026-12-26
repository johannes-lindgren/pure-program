import { array, chain, map, object, optional, parseJson, parseNumber, parseString, type Parser } from "pure-parse";

/**
 * Works with any kind of item: the linter follows which parser it is given.
 * `JSON.parse` would throw an error that no type tells about. `parseJson` returns it.
 */
const list = <T>(parseItem: Parser<T>) => chain(parseJson, object({ items: array(parseItem) }));

const parsePerson = object({ name: parseString, age: optional(parseNumber) });
export const parsePeople = list(parsePerson); // Fine: `useMemo` can call this.

const parseLogged = map(parseString, (name) => {
  console.log("Parsed", name);
  return name;
});
export const parseLoggedPeople = list(object({ name: parseLogged })); // Fine to create, but not to call in `useMemo`.
