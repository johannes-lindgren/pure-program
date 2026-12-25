import ts from "@pure-program/typescript";
import { on, visitor, type Rule } from "../rule.js";

/** The type `any`, which turns off all checks of types. */
export const noAny: Rule = {
  name: "no-any",
  create: ({ report }) => visitor(on([ts.SyntaxKind.AnyKeyword], (node) => report(node, "`any` turns off type checking. Use `unknown` instead, or the real type."))),
};
