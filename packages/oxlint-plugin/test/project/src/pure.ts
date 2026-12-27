import { log } from "./log.js";

/** @pure */
export const double = (value: number): number => {
  log("é");
  return value * 2;
};
log("imported");
export const user = JSON.parse("{}") as { name: string };
// pure-program-ignore no-assertion: the text is constant
export const other = JSON.parse("{}") as { name: string };
// oxlint-disable-next-line pure-program/check
export const last = JSON.parse("{}") as { name: string };
