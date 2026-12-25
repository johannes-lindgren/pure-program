<script setup lang="ts">
import { ref } from "vue";
import Badge from "./Badge.vue";

const props = defineProps<{ user?: { name: string } }>();

const letters = ref(["a", "b"]);
const input = ref<HTMLInputElement>();
</script>

<!-- Each line here has a mistake that `pure-program check` finds, except for the last. -->
<template>
  <Badge :text="letters.length" />
  <Badge />
  <p>{{ leters }}</p>
  <p>{{ props.user!.name }}</p>
  <p>{{ props.user.name }}</p>
  <p v-for="letter in letters" :key="letter">{{ letter.toUppercase() }}</p>
  <input ref="input" @input="(event: MouseEvent) => event.button" />
  <Badge v-if="props.user" :text="props.user.name" />
</template>
