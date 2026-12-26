import { relative } from "node:path";
import { createPurityRule, nameOfEffect, unknownEffectIn, type AcceptedImport, type EffectOutside } from "@pure-program/eslint-utils";
import type { JSONSchema } from "@typescript-eslint/utils";
import { changeOutsideSchema } from "./effect-schemas.js";
import { isFileIn } from "./files.js";

/** Files that are there to do something when they run. */
export interface Script {
  /** A file, or a pattern such as `scripts/*.ts`, from the folder where ESLint runs. */
  path: string;
  /** The only effects that they may have. Without it, they can have any. */
  effects?: EffectOutside[];
}

export interface PureModulesOptions {
  /** What importing a library may do, also if another file imports it. */
  allow?: AcceptedImport[];
  scripts?: Script[];
}

const listOf = (required: string[]): JSONSchema.JSONSchema4 => ({
  type: "array",
  items: {
    type: "object",
    properties: { path: { type: "string", minLength: 1 }, effects: { type: "array", items: { anyOf: [{ type: "string" }, changeOutsideSchema] } } },
    required,
    additionalProperties: false,
  },
});

export const pureModules = createPurityRule<"notPure" | "notAccepted" | "notAcceptedInScript", [PureModulesOptions?]>({
  meta: {
    type: "problem",
    docs: { description: "Disallow side effects when a module is imported" },
    messages: {
      notPure: "Importing this module must not have side effects, but this {{reason}}.",
      notAccepted: "Importing this module must not have side effects, but this {{reason}}. The config does not accept {{effects}} here.",
      notAcceptedInScript: "This script must only do what the config accepts, but this {{reason}}. The config does not accept {{effects}} here.",
    },
    // An update of a library could have other effects, so those of `allow` have to be there.
    schema: [{ type: "object", properties: { allow: listOf(["path", "effects"]), scripts: listOf(["path"]) }, additionalProperties: false }],
  },
  create: (context, purity) => {
    const [options] = context.options;
    if (!options) {
      return {
        Program: ({ body }) => {
          for (const statement of body) {
            const reason = purity.importReason(statement);
            if (reason !== undefined) context.report({ node: statement, messageId: "notPure", data: { reason } });
          }
        },
      };
    }
    const { allow = [], scripts = [] } = options;
    const mistake = unknownEffectIn([...allow, ...scripts].flatMap(({ effects = [] }) => effects).filter((effect) => typeof effect === "string"), purity.namedEffects);
    if (mistake !== undefined) throw new Error(mistake);
    const path = relative(context.cwd, context.filename).replaceAll("\\", "/");
    const own = scripts.filter((script) => isFileIn(script.path, path));
    if (own.some(({ effects }) => effects === undefined)) return {};
    const accepted = own.flatMap(({ effects = [] }) => effects.map(nameOfEffect));
    return {
      Program: ({ body }) => {
        for (const statement of body) {
          const found = purity.importReasonBesides(statement, accepted, allow);
          if (!found) continue;
          const effects = found.effects.map((name) => `\`${name}\``).join(", ");
          context.report({ node: statement, messageId: own.length > 0 ? "notAcceptedInScript" : "notAccepted", data: { reason: found.reason, effects } });
        }
      },
    };
  },
});
