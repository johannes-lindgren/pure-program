/**
 * What the rules about correctness report in a template, by rule. They need to know the types.
 *
 * `«user!»` is a mistake that the rule finds, and `«types:p»` one that another rule finds.
 * Everything without a mark is fine. `use` names what a component imports.
 */
const from = (file, names) => `import { ${names} } from "./${file}";\n`;
const shop = (names) => from("shop", names);

export const typeCases = {
  types: [
    // Anything that TypeScript itself reports.
    { script: shop("user"), template: `<p>{{ user.«nam» }}</p>` },
    { script: shop("user"), template: `<p>{{ «usr».name }}</p>` },
    { script: shop("count"), template: `<p «title»="a" :«title»="count" />`.replace("«title»", "class") },
    { script: shop("maybeUser"), template: `<p>{{ «maybeUser».name }}</p>` },
    { script: shop("maybeUser"), template: `<p v-if="maybeUser">{{ maybeUser.name }}</p>\n  <p v-else>{{ «maybeUser».name }}</p>` },
    { script: shop("users"), template: `<p v-for="user in users" :key="user.name">{{ user.«nam» }}</p>` },
    { script: shop("greet, count"), template: `<p @click="greet(«count»)">{{ greet(«count») }}</p>` },
    { script: `import SaveButton from "./SaveButton.vue";`, template: `<SaveButton :«before-save»="1" />` },
    { script: `import AnimalList from "./AnimalList.vue";`, template: `<«AnimalList» />` },
    { script: `import UserSlot from "./UserSlot.vue";`, template: `<UserSlot><template #default="{ name }">{{ name.«size» }}</template></UserSlot>` },
    { script: `import UserSlot from "./UserSlot.vue";`, template: `<UserSlot v-slot="user">{{ user.name }} {{ user.nickname?.length }}</UserSlot>` },
    { script: shop("text"), template: `<input v-model="text" /><input :value="text" @input="text = ''" />` },
    { script: shop("count"), template: `<button @click="count++">{{ count }}</button><button @click="«count» = 'a'" />` },
  ],
  "no-non-null": [
    { script: shop("maybeUser"), template: `<p>{{ «maybeUser!».name }}</p>` },
    { script: shop("maybeUser"), template: `<p :title="«maybeUser!».name" />` },
    { script: shop("maybeUser"), template: `<p v-bind:title="«maybeUser!».name" />` },
    { script: shop("maybeUser"), template: `<p :class="{ big: «maybeUser!».name === 'Ada' }" />` },
    { script: shop("maybeUser"), template: "<p :style=\"[{ color: `${«maybeUser!».name}` }]\" />" },
    { script: shop("maybeUser"), template: `<p v-if="«maybeUser!».nickname" />` },
    { script: shop("maybeUser, isOpen"), template: `<p v-if="isOpen" />\n  <p v-else-if="«maybeUser!».nickname" />` },
    { script: shop("maybeUser"), template: `<p v-show="«maybeUser!».nickname" />` },
    { script: shop("maybeUser"), template: `<p v-html="«maybeUser!».name" />` },
    { script: shop("maybeUser"), template: `<p v-text="«maybeUser!».name" />` },
    { script: shop("maybeUser"), template: `<p v-for="letter in «maybeUser!».name" :key="letter" />` },
    { script: shop("users"), template: `<p v-for="user in users" :key="«user.nickname!»" />` },
    { script: shop("maybeUser"), template: `<input v-model="«maybeUser!».name" />` },
    { script: shop("maybeUser, log"), template: `<p @click="log(«maybeUser!».name)" />` },
    { script: shop("maybeUser, log"), template: `<p v-on:click="() => log(«maybeUser!».name)" />` },
    { script: shop("maybeUser, log"), template: `<p @click.once="log(1); log(«maybeUser!».name)" />` },
    { script: `import SaveButton from "./SaveButton.vue";\n${shop("maybeUser, log")}`, template: `<SaveButton @save="log(«maybeUser!».name)" />` },
    { script: `import UserSlot from "./UserSlot.vue";`, template: `<UserSlot><template #default="{ nickname }">{{ «nickname!».length }}</template></UserSlot>` },
    { script: `import UserSlot from "./UserSlot.vue";`, template: `<UserSlot v-slot="slot">{{ «slot.nickname!».length }}</UserSlot>` },
    { script: shop("maybeUser"), template: `<slot :name="«maybeUser!».name" />` },
    { script: shop("maybeUser"), template: `<component :is="«maybeUser!».name" />` },
    { script: `const props = defineProps<{ name?: string }>();`, template: `<p>{{ «name!».length }} {{ «props.name!».length }}</p>` },
    // The places are right after other lines, other letters, and what HTML writes differently.
    { script: shop("maybeUser"), template: `<p>å 🎉 {{ «maybeUser!».name }}</p>` },
    { script: shop("maybeUser"), template: `<p\n    class="a"\n    :title="\n      «maybeUser!».name\n    "\n  />` },
    { script: shop("maybeUser"), template: `<p>{{ maybeUser?.name }} {{ maybeUser !== undefined && !maybeUser.nickname }} wow!</p>` },
  ],
  "no-assertion": [
    { script: shop("unknown, use"), template: `<p :title="«unknown as string»">{{ use(«unknown as string») }}</p>` },
    { script: shop("unknown, log"), template: `<p @click="log(«unknown as string»)" />` },
    { script: shop("unknown"), template: `<p v-for="name in («unknown as string[]»)" :key="name">{{ name }}</p>` },
    { script: shop("text"), template: `<p>{{ text }} as string {{ ['a'] as const }}</p>` },
  ],
  "no-any": [
    { script: shop("use"), template: `<p>{{ use((value: «any») => 1) }}</p>` },
    { script: shop("log"), template: `<p @click="(event: «any») => log(event)" />` },
    { script: shop("log"), template: `<p @click="(event: unknown) => log(event)">any</p>` },
  ],
  "no-unsafe-any": [
    { script: shop("untyped"), template: `<p>{{ «untyped».name }}</p>` },
    { script: shop("untyped"), template: `<p :title="«untyped»" />` },
    { script: shop("untyped"), template: `<p :title="«untyped».name" />` },
    { script: shop("untyped, greet"), template: `<p>{{ greet(«untyped») }}</p>` },
    { script: shop("untyped"), template: `<p @click="«untyped»()" />` },
    { script: shop("untyped"), template: `<p v-for="item in untyped" :key="«item»">{{ «item».name }}</p>` },
    { script: `const letters = ["a"];`, template: `<p v-for="letter in letters" :key="letter">{{ «letter.«types:toUppercase»»() }}</p>` },
    // Showing it, or passing it to where anything is accepted.
    { script: shop("untyped, use"), template: `<p>{{ untyped }} {{ use(untyped) }}</p>` },
  ],
  "no-floating-promises": [
    { script: shop("save, log"), template: `<button @click="«save();» log(1)" />` },
    { script: shop("save, log"), template: `<button @click="() => { «save();» log(1); }" />` },
    { script: shop("save, names"), template: `<button @click="if (names.length > 0) «save();»" />` },
    // Vue waits for what a handler returns, and passes on errors.
    { script: shop("save, names"), template: `<button @click="save()" @focus="names.length > 0 && save()" />` },
    { script: shop("save, log"), template: `<button @click="async () => { await save(); log(1); }" />` },
    { script: shop("save, log"), template: `<button @click="void save(); log(1)" />` },
  ],
  "no-misused-promises": [
    { script: shop("load"), template: `<p v-if="«types:«no-unnecessary-condition:«load()»»»" />` },
    { script: shop("save, names"), template: `<button @click="names.forEach(«async () => { await save(); }»)" />` },
    { script: shop("save, names"), template: `<button @click="names.forEach(«save»)" />` },
    { script: `import SaveButton from "./SaveButton.vue";\n${shop("save")}`, template: `<SaveButton :before-save="«save»" />` },
    { script: `import SaveButton from "./SaveButton.vue";\n${shop("save")}`, template: `<SaveButton :on-finish="«save»" />` },
    { script: `import SaveButton from "./SaveButton.vue";\n${shop("save")}`, template: `<SaveButton :before-save="«async () => { await save(); }»" />` },
    // Vue handles the errors of all handlers of events, also those of components.
    { script: shop("save"), template: `<button @click="save" @focus="async () => { await save(); }" />` },
    { script: `import SaveButton from "./SaveButton.vue";\n${shop("save")}`, template: `<SaveButton @save="save" /><SaveButton @save="save()" />` },
  ],
  "await-thenable": [
    { script: shop("count"), template: `<p @click="async () => { «await count»; }" />` },
    { script: shop("save"), template: `<p @click="async () => { await save(); }" />` },
  ],
  "return-await": [
    { script: shop("load"), template: `<p @click="async () => { try { return «load()»; } catch { return undefined; } }" />` },
    { script: shop("load"), template: `<p @click="async () => { try { return await load(); } catch { return undefined; } }" />` },
  ],
  "no-unnecessary-condition": [
    { script: shop("user"), template: `<p v-if="«user»" />` },
    { script: shop("isOpen, user"), template: `<p v-if="isOpen" />\n  <p v-else-if="«user»" />\n  <p v-else />` },
    { script: shop("user"), template: `<p>{{ user«?.»name }}</p>` },
    { script: shop("user"), template: `<p>{{ «user.name» ?? "nobody" }}</p>` },
    { script: shop("user"), template: `<p>{{ «user» ? 1 : 2 }}</p>` },
    { script: shop("user, isOpen"), template: `<p :class="{ big: «user» && isOpen }" />` },
    { script: shop("isOpen"), template: `<p v-if="isOpen"><b v-if="«isOpen»" /></p>` },
    { script: shop("maybeUser, names, isOpen"), template: `<p v-if="maybeUser" />\n  <p v-else-if="names.length" />\n  <p v-else-if="!isOpen" />\n  <p v-else />` },
    { script: shop("optional, names"), template: `<p>{{ optional ?? names[0] ?? "nobody" }} {{ names[0]?.length }}</p>` },
    { script: shop("users"), template: `<p v-for="user in users" :key="user.name"><b v-if="user.nickname">{{ user.nickname }}</b></p>` },
    // Vue looks at whether a component is there. That is not a condition of somebody.
    { script: `import UserSlot from "./UserSlot.vue";`, template: `<UserSlot><template #default="{ name }">{{ name }}</template></UserSlot>` },
  ],
  "no-unused-expressions": [
    { script: shop("count"), template: `<p @click="«count === 1;» count++" />` },
    { script: shop("names"), template: `<p @click="() => { «names.length;» }" />` },
    { script: shop("count, names, user"), template: `<p :title="user.name">{{ count }} {{ names.length }} {{ count === 1 }}</p>` },
    { script: shop("names, log"), template: `<p @click="names.length > 0 && log(1)" />` },
  ],
  "no-confusing-void-expression": [
    { script: shop("log"), template: `<p :title="[«log(1)»].join()" />` },
    { script: `import SaveButton from "./SaveButton.vue";\n${shop("log")}`, template: `<SaveButton @save="log(1)" />` },
    { script: shop("log"), template: `<p @click="log(1)" @focus="() => log(1)" @blur="() => { log(1); }" />` },
  ],
  "no-useless-default-assignment": [
    { script: `import UserSlot from "./UserSlot.vue";`, template: `<UserSlot><template #default="{ name = «'x'», nickname = 'y' }">{{ name }} {{ nickname }}</template></UserSlot>` },
  ],
  "no-base-to-string": [
    { script: shop("user"), template: `<p>{{ «user».toString() }}</p>` },
    // Vue shows an object as JSON.
    { script: shop("user, names, text"), template: `<p>{{ user }} {{ names }} {{ text.toString() }}</p>` },
  ],
  "no-primitive-constructor": [
    { script: shop("text, names"), template: `<p :title="«String(text)»">{{ names.filter(«Boolean») }} {{ «Number(text)» }}</p>` },
    { script: `import SaveButton from "./SaveButton.vue";\ndefineProps({ size: Number });`, template: `<SaveButton />{{ size }}` },
  ],
  "no-deprecated": [
    { script: `const save = {\n  /** @deprecated */\n  now: (): void => {},\n  later: (): void => {},\n};`, template: `<p @click="save.«now»()" @focus="save.later()" />` },
  ],
  "prefer-nullish-coalescing": [
    { script: shop("optional"), template: `<p :title="optional «||» 'none'">{{ optional ?? "none" }}</p>` },
    { script: shop("optional, text"), template: `<p v-if="optional || text" />` },
  ],
  "require-array-sort-compare": [
    { script: shop("names"), template: `<p :title="[1, 2].«toSorted»().join()">{{ names.toSorted() }}</p>` },
  ],
  "restrict-template-expressions": [
    { script: shop("optional"), template: "<p>{{ `${«optional»}` }}</p>" },
    { script: shop("optional"), template: "<p :title=\"`${«optional»}`\" />" },
    { script: shop("count, text"), template: "<p :title=\"`${count}`\">{{ `${text}` }}</p>" },
  ],
  "restrict-plus-operands": [
    { script: shop("text, count"), template: `<p :title="«text + count»">{{ «text + count» }}</p>` },
    { script: shop("text, count"), template: `<p :title="text + '!'">{{ count + 1 }}</p>` },
  ],
  "no-unsafe-unary-minus": [
    { script: shop("text"), template: `<p>{{ «-text» }}</p>` },
    { script: shop("count"), template: `<p>{{ -count }}</p>` },
  ],
  "unbound-method": [
    { script: shop("formatter, names"), template: `<p>{{ names.map(«formatter.format») }}</p>` },
    { script: shop("account"), template: `<p @click="«account.close»" />` },
    { script: shop("formatter, account"), template: `<p @click="account.close()">{{ formatter.format("a") }}</p>` },
  ],
  "no-unsafe-method": [
    { script: from("animals", "walk, dogWalker"), template: `<p @click="walk(«dogWalker»)" />` },
    { script: from("animals", "walk, animalWalker"), template: `<p @click="walk(animalWalker)" />` },
  ],
  "no-unsafe-property-value": [
    { script: from("form", "form, key, submit"), template: `<p @click="submit({ ...form, «[key]: 'x'» })" />` },
    { script: from("form", "form, submit"), template: `<p @click="submit({ ...form, name: 'x' })" />` },
  ],
  "no-unsafe-type-argument": [
    { script: `import { inject } from "vue";`, template: `<p>{{ inject<string>("name") }}</p>` },
  ],
  "no-unsafe-type-guard": [
    { script: shop("unknown, use"), template: `<p>{{ use((value: unknown): «value is string» => value !== 1) }}</p>` },
    { script: shop("unknown, use"), template: `<p>{{ use((value: unknown): value is string => typeof value === "string") }}</p>` },
  ],
  "no-unsafe-type-parameter": [
    { script: shop("use"), template: `<p>{{ use(<«T»,>(): T => { throw new Error("no"); }) }}</p>` },
    { script: shop("use"), template: `<p>{{ use(<T,>(value: T): T => value) }}</p>` },
  ],
  "no-unsafe-enum-comparison": [
    { script: from("enums", "size"), template: `<p v-if="«size === 1»" />` },
    { script: from("enums", "size, Size"), template: `<p v-if="size === Size.Large" />` },
  ],
  "no-unsafe-enum-assignment": [
    { script: from("enums", "resize"), template: `<p @click="resize(«1»)" />` },
    { script: from("enums", "resize, Size"), template: `<p @click="resize(Size.Large)" />` },
  ],
  "no-array-delete": [
    { script: shop("names"), template: `<p @click="() => { «delete names[0]»; }" />` },
  ],
  "no-for-in-array": [
    { script: shop("names, log"), template: `<p @click="() => { «for (const index in names») log(index); }" />` },
    // This is another `in`.
    { script: shop("names"), template: `<p v-for="(name, index) in names" :key="index">{{ name }}</p>` },
    { script: shop("user"), template: `<p v-for="(value, name) in user" :key="name">{{ value }}</p>` },
  ],
  "no-misused-spread": [
    { script: shop("names, use"), template: `<p>{{ use({ «...names» }) }}</p>` },
    { script: shop("text"), template: `<p>{{ [«...text»] }}</p>` },
    { script: shop("names, use"), template: `<p>{{ use([...names]) }}</p>` },
  ],
  "only-throw-error": [
    { script: "", template: `<p @click="() => { throw «'no'»; }" />` },
  ],
  "use-unknown-in-catch-callback-variable": [
    { script: shop("load, log"), template: `<p @click="load().catch((«error») => { log(error); })" />` },
    { script: shop("load, log"), template: `<p @click="load().catch((error: unknown) => { log(error); })" />` },
  ],
  "no-ts-comment": [
    { script: shop("text"), template: `<p>{{ «/* @ts-ignore */» text }}</p>` },
    { script: shop("user"), template: `«<!-- @vue-ignore -->»\n  <p>{{ user.«types:nam» }}</p>` },
    { script: shop("text"), template: `<!-- ts-ignore -->\n  <p>@ts-ignore {{ text }}</p>` },
  ],
  // What is about types and declarations is rare in a template, but a function in it can have it.
  "no-var": [{ script: shop("log"), template: `<p @click="() => { «var value = 1»; log(value); }" />` }],
  "no-declare": [{ script: shop("log"), template: `<p @click="() => { log(class { «declare» name: string; }); }" />` }],
  "no-invalid-void-type": [{ script: shop("log"), template: `<p @click="() => { const value = (): «void» | string => ''; log(value); }" />` }],
  "no-wrapper-object-types": [{ script: shop("use"), template: `<p>{{ use((value: «String») => 1) }}</p>` }],
  "no-unsafe-function-type": [{ script: shop("use"), template: `<p>{{ use((value: «Function») => 1) }}</p>` }],
  "no-empty-object-type": [{ script: shop("use"), template: `<p>{{ use((value: «{}») => 1) }}</p>` }],
  "no-generated-empty-object-type": [{ script: shop("use"), template: `<p>{{ use((value: «Omit<{ a: 1 }, 'a'>») => 1) }}</p>` }],
  "no-misused-new": [{ script: shop("log"), template: `<p @click="() => { interface A { «new (): A;» } log((value: A) => 1); }" />` }],
  "no-duplicate-enum-values": [{ script: shop("log"), template: `<p @click="() => { enum A { B = 1, «C = 1» } log(A.B); }" />` }],
  "no-mixed-enums": [{ script: shop("log"), template: `<p @click="() => { enum A { B = 1, C = «'c'» } log(A.B); }" />` }],
  "no-unsafe-declaration-merging": [{ script: shop("log"), template: `<p @click="() => { interface «A» { a: 1 } class «A» {} log(A); }" />` }],
  "no-unsafe-class-instance-assignment": [{ script: shop("log, Account"), template: `<p @click="() => { const other: Account = «{ owner: '', close: () => {} }»; log(other); }" />` }],
  "related-getter-setter-pairs": [
    { script: shop("log"), template: `<p @click="() => { log(class { get a(): «string» { return ''; } set a(value: number) { log(value); } }); }" />` },
  ],
};
