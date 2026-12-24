<script lang="ts">
// Unlike in `setup`, this runs when the file is imported.
const loadedAt = new Date(); // Mistake

export const title = "Page";
</script>

<script setup lang="ts">
const openedAt = new Date();
</script>

<template>
  <p>Loaded at {{ loadedAt.toLocaleTimeString() }}, opened at {{ openedAt.toLocaleTimeString() }}</p>
</template>
