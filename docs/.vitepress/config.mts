import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { defineConfig } from "vitepress";
import benchmark from "../reference/benchmark.data.mjs";
import { picturesOf } from "./speed.js";

const BASE = "/pure-program/";
const GITHUB = "https://github.com/johannes-lindgren/pure-program";

export default defineConfig({
  title: "pure-program",
  description: "Checks TypeScript projects for type errors, unsafe code, and side effects",
  // The site is at https://johannes-lindgren.github.io/pure-program/
  base: BASE,
  cleanUrls: true,
  head: [["link", { rel: "icon", type: "image/svg+xml", href: `${BASE}logo.svg` }]],
  markdown: {
    config: (md) => {
      // Without this, Vue runs `{{ ... }}` in code within a sentence.
      const render = md.renderer.rules.code_inline;
      md.renderer.rules.code_inline = (tokens, index, options, env, self) => {
        tokens[index]?.attrSet("v-pre", "");
        return render?.(tokens, index, options, env, self) ?? self.renderToken(tokens, index, options);
      };
    },
  },
  // Without this, the worker of the playground could not load parts of its code later.
  vite: { worker: { format: "es" } },
  // The README shows these, so they have the newest results too.
  buildEnd: ({ outDir }) => {
    for (const [name, picture] of picturesOf(benchmark.load())) writeFileSync(join(outDir, name), picture);
  },
  themeConfig: {
    logo: "/logo.svg",
    nav: [
      { text: "Guide", link: "/guide/getting-started", activeMatch: "/(guide|frameworks)/" },
      { text: "Rules", link: "/correctness/", activeMatch: "/correctness/" },
      { text: "Libraries", link: "/libraries/", activeMatch: "/libraries/" },
      { text: "Reference", link: "/reference/config", activeMatch: "/reference/" },
      { text: "Playground", link: "/playground" },
    ],
    sidebar: [
      {
        text: "Introduction",
        items: [
          { text: "Why pure-program", link: "/guide/why" },
          { text: "How it works", link: "/guide/how-it-works" },
          { text: "Getting started", link: "/guide/getting-started" },
          { text: "Check a project", link: "/guide/checking" },
          { text: "Platforms", link: "/guide/platforms" },
          { text: "Gradual adoption", link: "/guide/adopting" },
          { text: "Editors", link: "/guide/editors" },
          { text: "Oxlint", link: "/guide/oxlint" },
          { text: "ESLint", link: "/guide/eslint" },
          { text: "WebAssembly", link: "/guide/webassembly" },
        ],
      },
      {
        text: "Effects",
        items: [
          { text: "Side effects on import", link: "/guide/pure-modules" },
          { text: "Purity", link: "/guide/pure-functions" },
          { text: "Tags", link: "/guide/tags" },
          { text: "Effects", link: "/guide/effects" },
          { text: "Changes to globals", link: "/guide/globals" },
          { text: "Errors and promises", link: "/guide/errors" },
          { text: "Limitations", link: "/guide/limits" },
        ],
      },
      {
        text: "Frameworks",
        items: [
          { text: "React", link: "/frameworks/react" },
          { text: "Vue", link: "/frameworks/vue" },
          { text: "Other frameworks", link: "/frameworks/content-mappers" },
        ],
      },
      {
        text: "Rules",
        items: [
          { text: "Overview", link: "/correctness/" },
          { text: "Unchecked types", link: "/correctness/unchecked-types" },
          { text: "declare", link: "/correctness/declare" },
          { text: "Type guards", link: "/correctness/type-guards" },
          { text: "Unchecked type arguments", link: "/correctness/claimed-types" },
          { text: "Wrong declarations", link: "/correctness/wrong-declarations" },
          { text: "Misleading types", link: "/correctness/misleading-types" },
          { text: "Promises and thrown errors", link: "/correctness/promises" },
          { text: "Overlooked values", link: "/correctness/overlooked-values" },
          { text: "Ineffective code", link: "/correctness/ineffective-code" },
          { text: "Operators and strings", link: "/correctness/operators" },
          { text: "Arrays, objects, and methods", link: "/correctness/objects" },
          { text: "Wider types", link: "/correctness/wider-types" },
          { text: "Invalidated checks", link: "/correctness/undone-checks" },
          { text: "Method parameters", link: "/correctness/methods" },
          { text: "Computed properties", link: "/correctness/property-values" },
          { text: "Enums", link: "/correctness/enums" },
          { text: "Compiler options", link: "/correctness/typescript-options" },
          { text: "Known exceptions", link: "/correctness/known-exceptions" },
        ],
      },
      {
        text: "Libraries",
        items: [
          { text: "Effect files", link: "/libraries/" },
          { text: "Override effects", link: "/libraries/trust" },
          { text: "Describe functions", link: "/libraries/callbacks" },
          { text: "Packages in a monorepo", link: "/libraries/your-packages" },
          { text: "Package survey", link: "/libraries/popular" },
        ],
      },
      {
        text: "Reference",
        items: [
          { text: "Configuration", link: "/reference/config" },
          { text: "Commands", link: "/reference/commands" },
          { text: "Custom ESLint rules", link: "/reference/eslint-rules" },
          { text: ".pts files", link: "/reference/pts-files" },
          { text: ".d.pts files", link: "/reference/d-pts-files" },
          { text: "Performance", link: "/reference/performance" },
        ],
      },
    ],
    outline: [2, 3],
    search: { provider: "local" },
    socialLinks: [{ icon: "github", link: GITHUB }],
    editLink: { pattern: `${GITHUB}/edit/main/docs/:path` },
  },
});
