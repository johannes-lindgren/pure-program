/** Which functions `allowed-effects` is about. */
import { expect, test } from "vitest";
import { problemsIn } from "./check-code.js";

const names = (code: string, functions?: RegExp, wrappers?: string[]): string[] =>
  problemsIn(`declare const memo: <F>(f: F) => F; let n = 0; ${code}`, { "allowed-effects": [{ ...(functions && { functions }), ...(wrappers && { wrappers }), allow: [] }] }).map(({ message }) => /^\S+/.exec(message)![0]);
test.each<[code: string, functions: RegExp | undefined, names: string[], wrappers?: string[]]>([
  ["export const a = () => { n++; }; export function b() { n++; } export const c = function () { n++; };", undefined, ["`a`", "`b`", "`c`"]],
  ["export const a = () => { n++; }; export function b() { n++; }", /^b$/, ["`b`"]],
  ["export class A { a() { n++; } get b() { return n++; } static c() { n++; } }", undefined, ["`a`", "`b`", "`c`"]],
  ["export class A { a() { n++; } b() { n++; } }", /^b$/, ["`b`"]],
  ["export const a = { b() { n++; }, c: () => { n++; } };", undefined, ["`b`", "`c`"]],
  ["export const a = memo(() => { n++; });", /^a$/, []],
  ["export const a = memo(() => { n++; });", /^a$/, ["`a`"], ["memo"]],
  ["export const a = memo(memo((() => { n++; })));", /^a$/, ["`a`"], ["memo"]],
  ["export const a = () => () => { n++; };", undefined, ["This"]],
  ["export default () => { n++; };", undefined, ["This"]],
  ["export const a = () => { const b = () => { n++; }; return b; };", /^b$/, ["`b`"]],
  ["export const a = (x: number) => x + 1;", undefined, []],
])("%s", (code, functions, expected, wrappers) => {
  expect(names(code, functions, wrappers)).toEqual(expected);
});
