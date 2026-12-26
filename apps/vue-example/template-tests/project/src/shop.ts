/** What the components in the tests use. */
import { computed, reactive, ref } from "vue";

export interface User {
  name: string;
  nickname?: string | undefined;
  address?: { city: string };
}
export const user: User = reactive({ name: "Ada" });
export const users = ref<User[]>([]);
export const maybeUser = ref<User>();
export const names = ref<string[]>(["Ada"]);
export const text = ref("");
export const optional = ref<string>();
export const count = ref(0);
export const isOpen = ref(false);
export const doubled = computed(() => count.value * 2);
export const unknown: unknown = "";
export const untyped = ref(JSON.parse("{}"));

export const save = async (): Promise<void> => {};
export const load = async (): Promise<User> => user;
export const log = (value: unknown): void => console.log(value);
export const use = (value: unknown): unknown => value;
export const greet = (name: string): string => `Hello ${name}`;
export const now = (): number => Date.now();
export const fail = (): string => {
  throw new Error("no");
};

export const formatter = {
  prefix: "#",
  format(value: string): string {
    return this.prefix + value;
  },
};

export class Account {
  owner = "Ada";
  close(): void {
    this.owner = "";
  }
}
export const account = new Account();
