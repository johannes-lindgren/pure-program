import ts from "@pure-program/typescript";
import { on, visitor, type Rule } from "../rule.js";

/** `value!`, and `let value!: string`. */
export const noNonNull: Rule = {
  name: "no-non-null",
  create: ({ report }) =>
    visitor(
      on([ts.SyntaxKind.NonNullExpression], (node) => report(node, "Nothing checks that this is not `null` or `undefined`. Check it in code instead of with `!`.")),
      on([ts.SyntaxKind.PropertyDeclaration, ts.SyntaxKind.VariableDeclaration], (node) => {
        if (node.exclamationToken) report(node.name, "Nothing checks that this has a value before it is used. Give it one here, or remove the `!`.");
      }),
    ),
};
