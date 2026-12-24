/**
 * Oxlint does not give plugins type information yet, so this plugin knows far
 * less than the ESLint one: it only sees `const f: Pure<...> = <function>`, and
 * cannot follow any call. It is here to show that the core runs in Oxlint.
 */
import { createAnalyzer } from "@pure-program/core";
import type { ESTree, Plugin, Rule } from "@oxlint/plugins";

const requirePure: Rule = {
  meta: {
    type: "problem",
    docs: { description: "Require functions declared as `Pure<F>` to be pure" },
    messages: {
      impure: "This function must be pure, but it has side effects.",
      unknown: "This function must be pure, but its purity could not be determined.",
    },
  },
  create: (context) => {
    let nextId = 0;
    const analyzer = createAnalyzer({
      facts: () => ({ callees: [], effects: ["unknown"] }),
    });

    return {
      VariableDeclarator: ({ id, init }) => {
        if (!init || !isFunction(init) || !isAnnotatedPure(id)) return;
        const purity = analyzer.purityOf(nextId++);
        if (purity !== "pure") context.report({ node: init, messageId: purity });
      },
    };
  },
};

const isFunction = (node: ESTree.Expression): boolean =>
  node.type === "ArrowFunctionExpression" || node.type === "FunctionExpression";

const isAnnotatedPure = (pattern: ESTree.BindingPattern): boolean => {
  const type = pattern.typeAnnotation?.typeAnnotation;
  return type?.type === "TSTypeReference" && type.typeName.type === "Identifier" && type.typeName.name === "Pure";
};

const plugin: Plugin = {
  meta: { name: "@pure-program/oxlint-plugin" },
  rules: { "require-pure": requirePure },
};

export default plugin;
