import clsx from "clsx";
import mitt from "mitt";

export const name = clsx("a", "b");
export const events = mitt();
export const start = Date.now();
