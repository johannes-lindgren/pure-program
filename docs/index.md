---
layout: home
hero:
  name: pure-program
  text: Correct TypeScript.<br>No syntax, no runtime.
  tagline: pure-program fills gaps in TypeScript. It analyses your code to find incorrect types, and infers the side effects that types do not show. You add it to your existing stack, without new syntax or dependencies at run time. If you remove it, your program works as before.
  actions:
    - theme: brand
      text: Getting started
      link: /guide/getting-started
    - theme: alt
      text: Why pure-program
      link: /guide/why
    - theme: alt
      text: Rules
      link: /correctness/
---

<script setup>
import SpeedChart from "./.vitepress/components/SpeedChart.vue";
</script>

<!-- README.md has the same slogan, description, and list. Change both: check-docs.mjs compares them. -->
<SpeedChart>

- **[Hidden effects](./guide/why.md#hidden-effects)** Shows which functions can throw, change their arguments, or have other side effects.
- **[Dependencies](./guide/pure-modules.md)** Finds side effects in the packages that you import, which matters for security and tree shaking.
- **[Incorrect types](./correctness/index.md)** Reports type assertions, type guards that do not prove their type, and other unchecked code.
- **[Incorrect declarations](./correctness/wrong-declarations.md)** Compares the `.d.ts` files of libraries with their JavaScript.
- **[Vue components](./frameworks/vue.md)** Checks `.vue` files, including the types in their templates.
- **[Gradual adoption](./guide/adopting.md)** Enable one rule or one directory at a time in an existing project.

</SpeedChart>
