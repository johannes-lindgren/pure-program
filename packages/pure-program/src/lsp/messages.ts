/** Reads and writes the messages of the Language Server Protocol, which are JSON with a header. */
import type { Readable, Writable } from "node:stream";

export interface Message {
  /** Only requests and their answers have one. */
  id?: number | string | null;
  /** Answers have none. */
  method?: string;
  params?: unknown;
}

const HEADER_END = "\r\n\r\n";

/** Calls `receive` for each message, until the input ends. Text that is no JSON is given to `fail`. */
export const readMessages = (input: Readable, receive: (message: Message) => void, fail: (error: Error) => void): void => {
  let rest: Buffer = Buffer.alloc(0);
  input.on("data", (part: Buffer) => {
    rest = Buffer.concat([rest, part]);
    for (;;) {
      const end = rest.indexOf(HEADER_END);
      if (end < 0) return;
      const start = end + HEADER_END.length;
      // In bytes, not in characters.
      const length = Number(/^content-length: *(\d+) *$/im.exec(rest.toString("latin1", 0, end))?.[1]);
      if (Number.isNaN(length)) {
        rest = rest.subarray(start);
        fail(new Error("A message has no Content-Length"));
        continue;
      }
      if (rest.length < start + length) return;
      const text = rest.toString("utf8", start, start + length);
      rest = rest.subarray(start + length);
      let message: Message;
      try {
        message = JSON.parse(text) as Message;
      } catch (error) {
        fail(error as Error);
        continue;
      }
      receive(message);
    }
  });
};

export const writeMessage = (output: Writable, message: object): void => {
  const text = JSON.stringify({ jsonrpc: "2.0", ...message });
  output.write(`Content-Length: ${Buffer.byteLength(text)}${HEADER_END}${text}`);
};
