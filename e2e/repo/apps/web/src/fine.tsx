import "./page.css";
import type { Pure } from "@pure-program/types";
import { rectToClientRect } from "@floating-ui/core";
import clsx from "clsx";
import { dayOf } from "@shop/dates";
import { pipe } from "fp-ts/function";
import mitt from "mitt";
import { jsx } from "react/jsx-runtime";
import { createContext, memo } from "react";

export const Theme = createContext("light");
export const Title = memo(({ text }: { text: string }) => jsx("h1", { children: text }));
export const events = mitt();

const map = <A, B>(list: A[], f: Pure<(item: A) => B>): B[] => list.map(f);
export const names = map([true, false], (isActive) => clsx("item", { isActive }));
export const days = map([1, 2], (time) => dayOf(time));
export const doubled = map([1, 2], (n) => pipe(n, (m) => m * 2));
export const rectangles = map([1, 2], (n) => rectToClientRect({ x: n, y: n, width: 1, height: 1 }));
