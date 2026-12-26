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

- **[Infers side effects](./guide/why.md#hidden-effects)** Shows which functions can throw, change their arguments, or access the network. It reads the code of libraries too, so you do not have to declare their effects.
- **[Scans npm packages](./guide/pure-modules.md)** Finds what the packages in your project do when you import them, for security and tree shaking.
- **[Reports incorrect types](./correctness/index.md)** Finds type assertions, type guards that do not prove their type, and other unchecked code.
- **[Reports incorrect declarations](./correctness/wrong-declarations.md)** Compares the `.d.ts` files of libraries with their JavaScript.
- **[Checks Vue components](./frameworks/vue.md)** Reads `.vue` files, including the types in their templates.
- **[Supports gradual adoption](./guide/adopting.md)** Lets you enable one rule or one directory at a time in an existing project.

</SpeedChart>
