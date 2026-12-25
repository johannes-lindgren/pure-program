<script setup lang="ts">
import { ref } from "vue";
import Badge from "./Badge.vue";
import Banner from "./Banner.vue"; // Mistake: this imports a style sheet.
import Cart from "./Cart.vue";
import Mistakes from "./Mistakes.vue";
import Page from "./Page.vue"; // Mistake: this reads the clock.
import WrongTemplate from "./WrongTemplate.vue";

// An empty input gives "".
const discount = ref<number | "">(10);
</script>

<template>
  <Badge text="Beta" />
  <Banner />
  <Page />
  <label>Discount: <input v-model.number="discount" type="number" min="0" max="100" />%</label>
  <Cart :discount="discount || 0" />
  <Mistakes :names="['Linus', 'Ada', 'Grace']" />
  <WrongTemplate />
</template>
