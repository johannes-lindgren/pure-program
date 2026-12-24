import type { Pure } from "@pure-program/types";
import { clsx } from "clsx";
import { discountedTotal, total, type Item } from "./pricing.js";
import { receipt } from "./receipt.js";
import { computed } from "./state.js";

let items: readonly Item[] = [{ name: "Pear", price: 3 }];

const fullPrice = computed(() => total(items)); // Reported by the linter: `items` can change.
const salePrice = computed(() => discountedTotal(items)); // Reported by the linter: this logs something.
const style = computed(() => clsx("total", { large: items.length > 3 })); // `clsx` is pure, but `items` is reported here too.
const format: Pure<(price: number) => string> = (price) => `€${price.toFixed(2)}`;

const render = (): void => {
  const element = document.querySelector("#total")!;
  element.className = style.value;
  element.textContent = `Total: ${format(fullPrice.value)}, on sale: ${format(salePrice.value)}`;
  document.querySelector("#receipt")!.textContent = receipt(items);
};

document.querySelector("#add")!.addEventListener("click", () => {
  items = [...items, { name: "Apple", price: 2 }];
  render();
});
render();
