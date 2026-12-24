/** What still has to be sent. It is described in `pure-program.config.ts`, because it keeps what it gets until then. */
const waiting: object[] = [];

export const enqueue = (message: object): void => {
  waiting.push(message);
  void fetch("/api/messages", { method: "POST", body: JSON.stringify(waiting) }).then(() => {
    waiting.length = 0;
  });
};
