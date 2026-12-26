import { ref } from "vue";

export interface Form {
  name: string;
  age: number;
}
export const form = ref<Form>({ name: "", age: 1 });
export const key = ref<keyof Form>("name");
export const submit = (value: Form): void => {
  form.value = value;
};
