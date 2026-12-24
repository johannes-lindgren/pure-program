<script setup lang="ts">
import styles from "./Badge.module.css"; // Fine: the styles are only used where the class name is.

defineProps<{ text: string }>();

// Fine too: this runs for each component, not on import.
console.log("New badge");
</script>

<template>
  <span :class="[styles['badge'], $style['round'], 'spaced']">{{ text }}</span>
</template>

<!-- Fine: these are not imports. -->
<style module>
.round {
  border-radius: 1em;
}
</style>

<style scoped>
.spaced {
  padding: 0.5em;
}
</style>
