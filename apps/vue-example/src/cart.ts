import { computed, type Ref } from "vue";

export interface Item {
  name: string;
  price: number;
  count: number;
}

export const totalOf = (items: readonly Item[]): number =>
  items.reduce((total, { price, count }) => total + price * count, 0);

/** The type `Ref` tells the rule that `items.value` is reactive. */
export const useTotal = (items: Ref<Item[]>) => computed(() => totalOf(items.value));
