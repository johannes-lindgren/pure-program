import { isSetupCode } from "@pure-program/analysis";
import type { Rule } from "../rule.js";

/** Importing a module must not do anything. */
export const pureModules: Rule = {
  name: "pure-modules",
  create: ({ file, purity, report }) => ({
    file: () => {
      for (const statement of file.statements) {
        // This runs for each component, not on import.
        if (isSetupCode(statement)) continue;
        const reason = purity.importReason(statement);
        if (reason !== undefined) report(statement, `Importing this module must not have side effects, but this ${reason}.`, reason);
      }
    },
  }),
};
