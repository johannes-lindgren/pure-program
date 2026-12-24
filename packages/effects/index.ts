// Made by `pure-program generate`, which writes over it. Your own changes go in pure-program.config.ts.
import type { Effects } from "pure-program";
import clsx from "#clsx";
import pureParse from "#pure-parse";
import react from "#react";
import reactDomClient from "#react-dom/client";
import vue from "#vue";

export default {
  clsx,
  "pure-parse": pureParse,
  react,
  "react-dom/client": reactDomClient,
  vue,
} satisfies Effects;
