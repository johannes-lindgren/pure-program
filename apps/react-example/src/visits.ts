// Mistakes: all of this happens as soon as another file imports this one.

/** The time when the app loaded, and not when the visit started. */
const startedAt = Date.now();

const listen = (): void => {
  window.addEventListener("beforeunload", () => console.log("Visit took", Date.now() - startedAt));
};
listen();

export const visitStart = (): string => new Date(startedAt).toLocaleTimeString();
