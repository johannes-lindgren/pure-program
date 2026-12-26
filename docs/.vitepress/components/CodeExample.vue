<!-- Examples of code, with the errors of `pure-program check` in the style of an editor. -->
<script setup>
import { withBase } from "vitepress";
import { computed, ref } from "vue";

// In `code`, `~` stands around the part with the wavy line.
const examples = [
  {
    file: "src/Age.tsx",
    code: `import { formatDistance } from "date-fns";

/** @pure */
const Age = ({ date, now }: Props) => (
  <time>{~formatDistance~(new Date(date), now)}</time>
);`,
    error: "This function must be `@pure`, but it calls `formatDistance`, which can throw.",
    consequence: "One invalid date, and the page fails to render.",
  },
  {
    file: "src/save.ts",
    code: `/** @effects network, mutates(button) */
const save = async (order: string, button: Button) => {
  button.disabled = true;
  await ~fetch~("/orders", { method: "POST", body: order });
  button.disabled = false;
};`,
    error: "This function must be `@effects network, mutates(button)`, but it calls `fetch`, which can throw.",
    consequence: "One failed request, and the button stays disabled.",
  },
  {
    file: "src/cheapest.ts",
    code: `/** @pure */
const cheapest = (items: Item[]) =>
  ~items.sort~((a, b) => a.price - b.price)[0];`,
    error: "This function must be `@pure`, but it calls `items.sort`.",
    consequence: "One call, and the list of the caller is in another order.",
  },
];

const TOKENS = /(?<comment>\/\*\*.*?\*\/)|(?<string>"[^"]*")|(?<keyword>\b(?:import|from|const|new|async|await)\b)|~(?<wrong>[^~]+)~/g;
/** The code in parts, each with the class for its colour. */
const partsOf = (code) => {
  const parts = [];
  let end = 0;
  for (const match of code.matchAll(TOKENS)) {
    const [kind, text] = Object.entries(match.groups).find(([, value]) => value !== undefined);
    parts.push({ text: code.slice(end, match.index) }, { kind, text });
    end = match.index + match[0].length;
  }
  return [...parts, { text: code.slice(end) }];
};
/** The odd parts were between backticks. */
const words = (message) => message.split("`");

const index = ref(0);
const example = computed(() => examples[index.value]);
</script>

<template>
  <figure class="code-example">
    <figcaption>
      <span>{{ example.file }}</span>
      <button type="button" @click="index = (index + 1) % examples.length">More examples ({{ index + 1 }} of {{ examples.length }})</button>
    </figcaption>
    <div aria-live="polite">
      <pre tabindex="0"><code><span v-for="({ kind, text }, part) of partsOf(example.code)" :key="part" :class="kind">{{ text }}</span></code></pre>
      <p class="message">
        <template v-for="(word, part) of words(example.error)" :key="part"><code v-if="part % 2 === 1">{{ word }}</code><template v-else>{{ word }}</template></template>
      </p>
      <p class="consequence">{{ example.consequence }}</p>
    </div>
    <div class="playground">
      <a :href="withBase('/playground')">Edit code in the playground</a>
    </div>
  </figure>
</template>

<style scoped>
.code-example {
  --keyword: #cf222e;
  --string: #0a3069;
  --comment: #59636e;
  --error: #cf222e;
  box-sizing: border-box;
  width: 100%;
  margin: 0;
  border: 1px solid var(--vp-c-divider);
  border-radius: 12px;
  background: var(--vp-code-block-bg);
  box-shadow: var(--vp-shadow-2);
  text-align: left;
}

.dark .code-example {
  --keyword: #ff7b72;
  --string: #a5d6ff;
  --comment: #9198a1;
  --error: #ff7b72;
}

figcaption {
  display: flex;
  justify-content: space-between;
  gap: 12px;
  padding: 10px 20px;
  border-bottom: 1px solid var(--vp-c-divider);
  color: var(--vp-c-text-2);
  font-size: 13px;
}

pre {
  box-sizing: border-box;
  min-height: 176px; /* That of the longest example, so that the page does not move. */
  margin: 0;
  padding: 20px 20px 12px;
  overflow-x: auto;
  color: var(--vp-c-text-1);
  font-family: var(--vp-font-family-mono);
  font-size: 13px;
  line-height: 24px;
}

.keyword { color: var(--keyword); }
.string { color: var(--string); }
.comment { color: var(--comment); }

.wrong {
  text-decoration: underline wavy var(--error) 1.5px;
  text-underline-offset: 4px;
  text-decoration-skip-ink: none;
}

.message {
  margin: 0 20px;
  padding: 10px 14px;
  border-left: 3px solid var(--error);
  border-radius: 0 6px 6px 0;
  background: var(--vp-c-bg);
  color: var(--vp-c-text-1);
  font-size: 14px;
  line-height: 22px;
}

.message code {
  font-family: var(--vp-font-family-mono);
  font-size: 13px;
}

.consequence {
  margin: 0;
  padding: 12px 20px;
  color: var(--vp-c-text-2);
  font-size: 14px;
  line-height: 22px;
}

.playground {
  padding: 0 20px 16px;
  font-size: 13px;
}

button,
a {
  color: var(--vp-c-brand-1);
  font-weight: 500;
}

button:hover,
a:hover {
  color: var(--vp-c-brand-2);
}
</style>
