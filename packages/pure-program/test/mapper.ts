/**
 * A content mapper for files that no framework has, to see that nothing is made for
 * one of them only. In `a.card`, code is between lines of `---`. After that comes
 * text with expressions in `{}`, for which the mapper makes a call of its own.
 * In `{$count}`, it reads the value of `count`, and `{!count}` does the same in another way.
 */
import { library, type Files } from "./repo.js";

const server = String.raw`
const transform = ({ content, fileName }) => {
  if (content.startsWith("crash")) process.exit(1);
  if (content.startsWith("fail")) throw new Error("no idea");
  const mappings = [];
  let text = "";
  const add = (start, end) => {
    mappings.push([text.length, end - start, start, end - start, 0]);
    text += content.slice(start, end);
  };
  const [, before, script] = /^(---\n)([^]*?)\n---(?:\n|$)/.exec(content) ?? [undefined, "", ""];
  add(before.length, before.length + script.length);
  const isTyped = !content.includes("// untyped");
  const type = isTyped ? ": unknown" : "";
  const read = isTyped ? 'declare const read: <T>(value: { value: T }) => [T];\n' : "";
  const card = read + 'console.log("made by the mapper");\nconst made = (show' + type + ') => show;\nmade(() => {\n';
  text += "\n" + card;
  for (const { index, 1: expression } of content.matchAll(/\{([^}]*)\}/g)) {
    if (index < before.length + script.length) continue;
    const [, sign, name, rest] = /^([$!]?)(\w*)([^]*)$/.exec(expression);
    const start = index + 1 + sign.length;
    text += "void (";
    if (sign === "$") {
      text += "read(";
      add(start, start + name.length);
      text += ")[0]";
      add(start + name.length, start + name.length + rest.length);
    } else if (sign === "!") {
      mappings.push([text.length, name.length + 6, start, name.length, 1]);
      text += name + ".value";
      add(start + name.length, start + name.length + rest.length);
    } else add(index + 1, index + 1 + expression.length);
    text += ");\n";
  }
  text += "});\nexport default made;\n";
  return { text, extension: isTyped ? ".ts" : ".js", mappings, diagnostics: [], supplemental: [] };
};
const answers = {
  initialize: () => ({ positionEncoding: "utf-16", diagnosticSource: "cards" }),
  openProject: () => ({}),
  closeProject: () => null,
  transform,
};
let waiting = Buffer.alloc(0);
process.stdin.on("data", (data) => {
  waiting = Buffer.concat([waiting, data]);
  for (;;) {
    const end = waiting.indexOf("\r\n\r\n");
    if (end === -1) return;
    const length = Number(/Content-Length: (\d+)/i.exec(waiting.subarray(0, end).toString())[1]);
    if (waiting.length < end + 4 + length) return;
    const { id, method, params } = JSON.parse(waiting.subarray(end + 4, end + 4 + length).toString());
    waiting = waiting.subarray(end + 4 + length);
    if (id === undefined) continue;
    const answer = { jsonrpc: "2.0", id };
    try {
      answer.result = answers[method](params);
    } catch (error) {
      answer.error = { code: -32603, message: error.message };
    }
    const body = JSON.stringify(answer);
    process.stdout.write("Content-Length: " + Buffer.byteLength(body) + "\r\n\r\n" + body);
  }
});
`;

/** The package, for `contentMappers: [{ package: "cards" }]` in the `tsconfig.json`. */
export const cards: Files = library("cards", "1.2.3", { "server.js": server }, {
  typescript: { contentMapper: { exec: ["node", "server.js"], extensions: [".card"], dynamicConfig: false } },
});
