import type { Pure } from "@pure-program/types";
import clsx from "clsx";
import { today } from "@shop/dates";
import { pipe } from "fp-ts/function";
import { createStore } from "redux";

export const start = today();
export const store = createStore((state: number = 0) => state);

const map = <A, B>(list: A[], f: Pure<(item: A) => B>): B[] => list.map(f);
export const names = map(["a"], (name) => clsx(name, Math.random()));
export const days = map(["a"], () => today());
export const logged = map([1, 2], (n) => pipe(n, (m) => console.log(m)));
