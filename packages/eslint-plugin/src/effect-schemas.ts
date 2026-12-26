/** Schemas for the options of rules, for the effects that say what they are about. */
import type { JSONSchema } from "@typescript-eslint/utils";

const exactly = (properties: Record<string, JSONSchema.JSONSchema4>): JSONSchema.JSONSchema4 => ({
  type: "object",
  properties,
  required: Object.keys(properties),
  additionalProperties: false,
});
const kind = (name: string): JSONSchema.JSONSchema4 => ({ type: "string", enum: [name] });
const text: JSONSchema.JSONSchema4 = { type: "string", minLength: 1 };

/** Such as `mutates(param(0))` or `escapes(thisObject)`. */
export const argumentSchema = (name: "mutates" | "escapes"): JSONSchema.JSONSchema4 =>
  exactly({ kind: kind(name), target: { anyOf: [exactly({ kind: kind("param"), index: { type: "integer", minimum: 0 } }), exactly({ kind: kind("this") })] } });

/** Such as `mutates(global("fetch"))`. */
export const changeOutsideSchema: JSONSchema.JSONSchema4 = exactly({
  kind: kind("mutates"),
  target: { anyOf: [exactly({ kind: kind("global"), name: text }), exactly({ kind: kind("variable"), name: text, file: text })] },
});
