/** For the rules about values that get a wider type. */
import { ref } from "vue";

export interface Animal {
  name: string;
}
export interface Dog extends Animal {
  bark: string;
}
export const dogs = ref<Dog[]>([]);
export const kennel: { dogs: Dog[] } = { dogs: [] };

export const addCat = (animals: Animal[]): void => {
  animals.push({ name: "Tom" });
};
export const countAll = (animals: Animal[]): number => animals.length;

export const input = { name: "Ann", retries: "many" };
export const configure = (options: { name?: string }): { retries: number } => ({ retries: 3, ...options });

export interface Walker {
  walk(animal: Animal): void;
}
export const walk = (walker: Walker): void => {
  walker.walk({ name: "Tom" });
};
export const dogWalker = {
  walk(dog: Dog): void {
    console.log(dog.bark);
  },
};
export const animalWalker = {
  walk(animal: Animal): void {
    console.log(animal.name);
  },
};
