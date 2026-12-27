/**
 * Reads the config, in a process of its own. The config is a program: it can
 * print something, which would end up between the messages to the editor, and
 * what it imports stays in memory, so that a change would have no effect.
 */
import "@pure-program/checker/start";
import type { Config } from "@pure-program/checker";

/** What the process answers. `undefined` if there is no config. */
export type ConfigAnswer = { config?: Config | { error: string } };

const { findConfig, readConfig, withExpressions } = await import("@pure-program/checker");
const folder = process.argv[2] ?? process.cwd();
const answer: ConfigAnswer = findConfig(folder) === undefined ? {} : { config: readConfig(folder) };
process.send?.(JSON.stringify(answer, withExpressions), () => process.exit());
