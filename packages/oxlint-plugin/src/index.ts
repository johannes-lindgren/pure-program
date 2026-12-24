/**
 * Oxlint does not give plugins type information yet, so this plugin knows far
 * less than the ESLint one: it only sees `const f = <function>` with the tag `@pure`, and
 * cannot follow any call. It is here to show that the core runs in Oxlint.
 */
import { createAnalyzer } from "@pure-program/core";
import type { ESTree, Plugin, Rule } from "@oxlint/plugins";

const requirePure: Rule = {
  meta: {
    type: "problem",
    docs: { description: "Require functions with the tag `@pure` to be pure" },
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
      VariableDeclaration: (node) => {
        const [declarator, ...others] = node.declarations;
        const init = declarator?.init;
        if (!init || others.length > 0 || !isFunction(init)) return;
        const statement = node.parent.type === "ExportNamedDeclaration" ? node.parent : node;
        if (!context.sourceCode.getCommentsBefore(statement).some(isTag)) return;
        const purity = analyzer.purityOf(nextId++);
        if (purity !== "pure") context.report({ node: init, messageId: purity });
      },
    };
  },
};

const isFunction = (node: ESTree.Expression): boolean =>
  node.type === "ArrowFunctionExpression" || node.type === "FunctionExpression";

const isTag = ({ type, value }: { type: string; value: string }): boolean => type === "Block" && /^\*(.*\n)*?[\s*]*@pure\b/.test(value);

const plugin: Plugin = {
  meta: { name: "@pure-program/oxlint-plugin" },
  rules: { "require-pure": requirePure },
};

export default plugin;
