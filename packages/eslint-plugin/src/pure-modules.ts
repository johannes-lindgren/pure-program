import { createPurityRule } from "@pure-program/eslint-utils";

export const pureModules = createPurityRule({
  meta: {
    type: "problem",
    docs: { description: "Disallow side effects when a module is imported" },
    messages: { notPure: "Importing this module must not have side effects, but this {{reason}}." },
    schema: [],
  },
  create: (context, purity) => ({
    Program: ({ body }) => {
      for (const statement of body) {
        const reason = purity.importReason(statement);
        if (reason !== undefined) context.report({ node: statement, messageId: "notPure", data: { reason } });
      }
    },
  }),
});
