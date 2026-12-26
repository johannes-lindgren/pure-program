import { defineConfig } from "vitepress";

const BASE = "/pure-program/";
const GITHUB = "https://github.com/johannes-lindgren/pure-program";

export default defineConfig({
  title: "pure-program",
  description: "Correctness for TypeScript: types that are true at run time, and functions without hidden side effects",
  // The site is at https://johannes-lindgren.github.io/pure-program/
  base: BASE,
  cleanUrls: true,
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
  themeConfig: {
    nav: [
      { text: "Guide", link: "/guide/getting-started", activeMatch: "/(guide|frameworks)/" },
      { text: "Correctness", link: "/correctness/", activeMatch: "/correctness/" },
      { text: "Libraries", link: "/libraries/", activeMatch: "/libraries/" },
      { text: "Reference", link: "/reference/config", activeMatch: "/reference/" },
    ],
    sidebar: [
      {
        text: "Start",
        items: [
          { text: "Getting started", link: "/guide/getting-started" },
          { text: "Check a project", link: "/guide/checking" },
          { text: "Adopt it step by step", link: "/guide/adopting" },
          { text: "Use it in ESLint", link: "/guide/eslint" },
        ],
      },
      {
        text: "Purity and effects",
        items: [
          { text: "What counts as pure", link: "/guide/pure-functions" },
          { text: "Tags", link: "/guide/tags" },
          { text: "Effects", link: "/guide/effects" },
          { text: "Errors and promises", link: "/guide/errors" },
          { text: "Pure modules", link: "/guide/pure-modules" },
          { text: "What it cannot promise", link: "/guide/limits" },
        ],
      },
      {
        text: "Frameworks",
        items: [
          { text: "React", link: "/frameworks/react" },
          { text: "Vue, Svelte and others", link: "/frameworks/vue" },
        ],
      },
      {
        text: "Correctness",
        items: [
          { text: "Overview", link: "/correctness/" },
          { text: "declare", link: "/correctness/declare" },
          { text: "Type guards", link: "/correctness/type-guards" },
          { text: "Types that you claim", link: "/correctness/claimed-types" },
          { text: "Wider types", link: "/correctness/wider-types" },
          { text: "Checks that are undone", link: "/correctness/undone-checks" },
          { text: "Methods that accept too little", link: "/correctness/methods" },
          { text: "Values that do not fit", link: "/correctness/property-values" },
          { text: "Options of TypeScript", link: "/correctness/typescript-options" },
          { text: "Known exceptions", link: "/correctness/known-exceptions" },
        ],
      },
      {
        text: "Libraries",
        items: [
          { text: "Effect files", link: "/libraries/" },
          { text: "What you take on trust", link: "/libraries/trust" },
          { text: "Describe a function", link: "/libraries/callbacks" },
          { text: "Packages in your repository", link: "/libraries/your-packages" },
          { text: "Popular packages", link: "/libraries/popular" },
        ],
      },
      {
        text: "Reference",
        items: [
          { text: "Configuration", link: "/reference/config" },
          { text: "Commands", link: "/reference/commands" },
          { text: "All errors", link: "/reference/errors" },
          { text: ".pts files", link: "/reference/pts-files" },
          { text: ".d.pts files", link: "/reference/d-pts-files" },
          { text: "Write your own ESLint rules", link: "/reference/eslint-rules" },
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
