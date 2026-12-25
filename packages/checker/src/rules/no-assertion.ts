import ts from "@pure-program/typescript";
import { on, visitor, type Rule } from "../rule.js";

/** Type assertions that TypeScript does not check: `value as User`. */
export const noAssertion: Rule = {
  name: "no-assertion",
  create: ({ file, program, report }) => {
    const checker = program.getTypeChecker();
    const check = (node: ts.AsExpression | ts.TypeAssertion): void => {
      // `as const` only makes a type more exact, and `any` has a rule of its own.
      if (ts.isConstTypeReference(node.type) || node.type.kind === ts.SyntaxKind.AnyKeyword) return;
      const from = checker.getTypeAtLocation(node.expression);
      const to = checker.getTypeAtLocation(node.type);
      if (to.flags & ts.TypeFlags.Unknown) return;
      const isAny = (from.flags & ts.TypeFlags.Any) !== 0;
      // TypeScript would also accept such a value without the assertion.
      if (!isAny && checker.isTypeAssignableTo(from, to)) return;
      report(node, `Nothing checks that this has the type \`${node.type.getText(file)}\`. Check it in code, or give the value the right type where it is made.`);
    };
    return visitor(on([ts.SyntaxKind.AsExpression, ts.SyntaxKind.TypeAssertionExpression], check));
  },
};
