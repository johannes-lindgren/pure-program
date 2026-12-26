import { ref } from "vue";

export enum Size {
  Small,
  Large,
}
export const size = ref<Size>(Size.Small);
export const resize = (to: Size): void => {
  size.value = to;
};
