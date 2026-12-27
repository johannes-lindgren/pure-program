/**
 * Translates `.vue` files to TypeScript in the browser, with Vue's own content mapper. Elsewhere, TypeScript starts that as
 * a process, which then starts another TypeScript to parse the scripts. Here, the checker itself parses them.
 */
import * as ast from "@typescript/native/ast";
import { API } from "@typescript/native/sync";
import { createIRPipeline, createVueSource, resolveVueCompilerOptions } from "@vue/content-mapper";
import { useServiceScript } from "@vue/content-mapper/lib/codegen/index.js";
import { toTransformResult } from "@vue/content-mapper/lib/result/transformResult.js";
import { vue, vueImports } from "../../../packages/presets/src/vue.ts";
import type { Framework } from "./checker.ts";
import { RULES } from "./examples.js";
import type { StartMapper } from "./wasi.ts";

const MAPPER = "@vue/content-mapper";

/** For each position in UTF-16 code units, the one in bytes, which the checker uses. */
const bytePositions = (text: string): Uint32Array => {
  const positions = new Uint32Array(text.length + 1);
  let bytes = 0;
  for (let index = 0; index < text.length; index++) {
    positions[index] = bytes;
    const code = text.charCodeAt(index);
    // Each half of a pair counts for two of the four bytes.
    bytes += code < 0x80 ? 1 : code < 0x800 || (code >= 0xd800 && code < 0xe000) ? 2 : 3;
  }
  positions[text.length] = bytes;
  return positions;
};

/**
 * What the mapper would get from `loadTypeScript`, which needs Node.js. The API gives no syntax errors. The mapper only asks
 * whether the code stops too early, so this looks for incorrect nodes at the end, as `loadTypeScript` does.
 */
const createTypeScript = (api: API) => {
  type Parsed = ReturnType<API["createSourceFile"]>["sourceFile"];
  const errorsAtEnd = (node: ast.Node, end: number): { start: number; length: number }[] => {
    if (node.end < end) return [];
    const errors = node.flags & ast.NodeFlags.ThisNodeHasError ? [{ start: node.end, length: 0 }] : [];
    node.forEachChild((child) => {
      errors.push(...errorsAtEnd(child, end));
    });
    return errors;
  };
  const parse = (name: string, text: string, scriptKind?: ast.ScriptKind): Parsed => {
    const { sourceFile } = api.createSourceFile(name, text, scriptKind === undefined ? {} : { scriptKind });
    return Object.defineProperty(sourceFile, "parseDiagnostics", { configurable: true, get: () => errorsAtEnd(sourceFile, text.trimEnd().length) });
  };
  return {
    ...ast,
    createSourceFile: (name: string, text: string, _version: unknown, _setsParents: unknown, scriptKind?: ast.ScriptKind) => parse(name, text, scriptKind),
    createSourceFiles: (files: readonly { fileName: string; sourceText: string; scriptKind?: ast.ScriptKind }[]) => files.map(({ fileName, sourceText, scriptKind }) => parse(fileName, sourceText, scriptKind)),
  };
};

const startMapper: StartMapper = (folder, readFile, ask) => {
  const decoder = new TextDecoder();
  const encoder = new TextEncoder();
  const api = new API({
    transport: {
      lastBytesSent: 0,
      lastBytesReceived: 0,
      requestSync: (method, payload) => decoder.decode(ask(method, encoder.encode(payload))),
      requestBinarySync: ask,
      close: () => {},
    },
  });
  const ts = createTypeScript(api);
  const options = resolveVueCompilerOptions(readFile, folder, { typesRoot: `node_modules/${MAPPER}/types` });
  const pipeline = createIRPipeline(ts, options);

  return (name, content) => {
    const snapshot = { getText: (start: number, end: number) => content.slice(start, end), getLength: () => content.length, getChangeRange: () => undefined };
    const source = createVueSource(ts, options, pipeline, name, snapshot);
    const result = toTransformResult(useServiceScript(ts, source, [])(), source.ir, content, true);
    const original = bytePositions(content);
    const virtual = bytePositions(result.text);
    const span = (positions: Uint32Array, start: number, length: number): [number, number] => [positions[start]!, positions[start + length]! - positions[start]!];
    return {
      ...result,
      diagnosticSource: "vue",
      mappings: result.mappings.map(([start, length, originalStart, originalLength, ...rest]) => [...span(virtual, start, length), ...span(original, originalStart, originalLength), ...rest]),
      diagnostics: result.diagnostics?.map((diagnostic) => {
        const [start, length] = span(original, diagnostic.start, diagnostic.length);
        return { ...diagnostic, start, length };
      }),
      diagnosticDirectives: result.diagnosticDirectives && {
        ...result.diagnosticDirectives,
        directives: result.diagnosticDirectives.directives.map(([start, length, from, to, ...rest]) => [...span(original, start, length), virtual[from]!, virtual[to]!, ...rest]),
      },
    };
  };
};

/** What `extends: [vue]` in the config gives the checker. */
export const framework: Framework = {
  extension: ".vue",
  package: MAPPER,
  settings: { effects: [vue.effects?.packages], reactive: vue.reactive, contentMappers: vue.contentMappers },
  rules: { ...RULES, "pure-modules": { allow: vueImports } },
  startMapper,
};
