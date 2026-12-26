import { clsx } from "clsx";
import { nanoid } from "nanoid";

/** @pure */
export const classOf = (name: string): string => clsx("name", name);
/** @pure */
export const idOf = (): string => nanoid();
export const length: string = classOf("a").length;
console.log(length);
