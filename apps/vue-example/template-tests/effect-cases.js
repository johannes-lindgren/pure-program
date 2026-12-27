/** The same as in `type-cases.js`, for the rules about effects. */
const from = (file, names) => `import { ${names} } from "./${file}";\n`;
const shop = (names) => from("shop", names);
const effects = (names) => from("effects", names);

/** Functions of the component itself. */
const OWN = `
const shout = (name: string) => name.toUpperCase();
const mark = (name: string) => { console.log(name); return name; };
const all = { shout, mark, loud: (name: string) => name + "!", late: (name: string) => name + Date.now().toString() };
let clicks = 0;
const click = () => { clicks++; };
const withClicks = (name: string) => \`\${name} \${clicks}\`;
`;

export const effectCases = {
  "require-pure": [
    // Functions that are written in the template.
    { script: effects("each") + shop("names"), template: `<p>{{ each(names, (name) => name + "!") }}</p>` },
    { script: effects("each") + shop("names"), template: `<p>{{ each(names, «(name) => name + Math.random().toString()») }}</p>` },
    { script: effects("each") + shop("names"), template: `<p :title="each(names, «() => new Date().toString()»).join()" />` },
    { script: effects("each") + shop("names"), template: `<p v-for="name in each(names, «() => Math.random().toString()»)" :key="name" />` },
    { script: effects("each") + shop("names"), template: `<p v-if="each(names, «() => Math.random().toString()»).length" />` },
    { script: effects("each") + shop("names, log"), template: `<p @click="log(each(names, «() => Math.random().toString()»))" />` },
    { script: effects("each") + shop("names"), template: `<p>{{ each(names, «() => { throw new Error("no"); }») }}</p>` },
    // Functions of the script.
    { script: effects("each") + shop("names") + OWN, template: `<p>{{ each(names, shout) }} {{ each(names, «mark») }}</p>` },
    { script: effects("each") + shop("names") + OWN, template: `<p>{{ each(names, (name) => shout(name)) }} {{ each(names, «(name) => mark(name)») }}</p>` },
    { script: effects("each") + shop("names") + OWN, template: `<p>{{ each(names, all.loud) }} {{ each(names, «all.late») }}</p>` },
    { script: effects("each") + shop("names") + OWN, template: `<p>{{ each(names, (name) => all.loud(name)) }} {{ each(names, «(name) => all.late(name)») }}</p>` },
    { script: effects("each") + shop("names") + OWN, template: `<p v-if="names.length" :title="each(names, «mark»).join()">{{ each(names, shout) }}</p>` },
    // Imported functions.
    { script: effects("each") + shop("names, greet"), template: `<p>{{ each(names, greet) }}</p>` },
    { script: effects("each") + shop("names, now"), template: `<p>{{ each(names, «() => now().toString()») }}</p>` },
    { script: effects("each") + shop("names, fail"), template: `<p>{{ each(names, «fail») }}</p>` },
    { script: `import * as shop from "./shop";\n${effects("each")}`, template: `<p>{{ each(shop.names.value, shop.greet) }} {{ each(shop.names.value, «shop.fail») }}</p>` },
    // Values that change: a variable, a ref, a computed property, a reactive object and a prop.
    { script: effects("each") + shop("names") + OWN, template: `<p @click="click">{{ each(names, «withClicks») }}</p>` },
    { script: effects("each") + shop("names, text"), template: `<p>{{ each(names, «(name) => name + text») }}</p>` },
    { script: effects("each") + shop("names, text"), template: `<p v-if="text">{{ each(names, «(name) => name + text») }}</p>` },
    { script: effects("each") + shop("names, doubled"), template: "<p>{{ each(names, «(name) => `${name} ${doubled}`») }}</p>" },
    { script: effects("each") + shop("names, user"), template: `<p>{{ each(names, «(name) => name + user.name») }}</p>` },
    { script: effects("each") + shop("names") + `const props = defineProps<{ end: string }>();`, template: `<p>{{ each(names, «(name) => name + props.end») }}</p>` },
    { script: effects("each") + shop("names") + `const end = "!";`, template: `<p>{{ each(names, (name) => name + end) }}</p>` },
    { script: effects("each") + shop("names"), template: `<p v-for="end in names" :key="end">{{ each(names, (name) => name + end) }}</p>` },
    // A ref with a function in it can get another one.
    { script: `import { shallowRef } from "vue";\n${effects("each")}${shop("names, greet")}const change = shallowRef(greet);`, template: `<p>{{ each(names, «change») }} {{ each(names, «(name) => change(name)») }}</p>` },
    // Changes of something outside.
    { script: effects("each") + shop("names, count"), template: `<p>{{ each(names, «(name) => { count++; return name; }») }}</p>` },
    { script: effects("each") + shop("names, user"), template: `<p>{{ each(names, «(name) => { user.name = name; return name; }») }}</p>` },
    // The other tags.
    { script: effects("attempt") + shop("log, fail"), template: `<p @click="attempt(() => log(1))" @focus="attempt(«() => fail()»)" @blur="attempt(«fail»)" />` },
    { script: effects("read") + shop("names"), template: `<p>{{ read((list) => list.length, names) }} {{ read(«(list) => list.sort()», names) }}</p>` },
    { script: effects("allowLog") + shop("log, now"), template: `<p @click="allowLog(() => log(1))" @focus="allowLog(«() => now()»)" @blur="allowLog(«now»)" />` },
    // A tag in the template itself.
    { script: shop("log"), template: `<p @click="() => { /** @pure */ const time = «() => Date.now()»; log(time()); }" />` },
    { script: shop("log"), template: `<p @click="() => { /** @pure */ const add = (a: number) => a + 1; log(add(1)); }" />` },
  ],
  "allowed-effects": [
    // What the config says about a function.
    { script: effects("onIdle") + shop("log"), template: `<p @click="onIdle(«() => log(1)»)" />` },
    { script: effects("onIdle"), template: `<p @click="onIdle(«() => console.log(1)»)" />` },
    { script: `${effects("onIdle")}${shop("log")}const tell = () => log(1);`, template: `<p @click="onIdle(«tell»)" />` },
    { script: effects("onIdle") + OWN, template: `<p @click="onIdle(«click»)" />` },
    { script: effects("onIdle") + shop("count, user, greet"), template: `<p @click="onIdle(() => count + 1)" @focus="onIdle(() => user.name)" @blur="onIdle(() => greet('Ada'))" />` },
    { script: effects("onIdle") + shop("count"), template: `<p @click="onIdle(«() => count++»)" />` },
    // What the config says about functions with some name.
    { script: shop("log"), template: `<p @click="() => { const «nameReducer» = () => log(1); nameReducer(); }" />` },
    { script: shop("greet, log"), template: `<p @click="() => { const nameReducer = () => greet('Ada'); log(nameReducer()); }" />` },
  ],
  "no-unsafe-mutation": [
    { script: from("animals", "addCat, dogs"), template: `<p @click="addCat(«dogs»)" />` },
    { script: from("animals", "addCat, dogs"), template: `<p v-if="dogs.length" @click="() => { addCat(«dogs»); }" />` },
    { script: from("animals", "addCat, kennel"), template: `<p @click="addCat(«kennel.dogs»)" />` },
    { script: from("animals", "addCat, type Dog") + `const props = defineProps<{ dogs: Dog[] }>();`, template: `<p @click="addCat(«dogs»)" @focus="addCat(«props.dogs»)" />` },
    { script: from("animals", "addCat, countAll, dogs"), template: `<p @click="addCat([...dogs])">{{ countAll(dogs) }}</p>` },
  ],
  "no-unsafe-spread": [
    { script: from("animals", "configure, input"), template: `<p>{{ configure(«input») }}</p>` },
    { script: from("animals", "configure, input"), template: `<p>{{ configure({ name: input.name }) }}</p>` },
  ],
  "no-unsafe-narrowing": [
    {
      script: shop("user") + `const clear = () => { user.nickname = undefined; };`,
      template: `<p @click="() => { if (user.nickname !== undefined) { clear(); user.nickname = «user.nickname».trim(); } }" />`,
    },
    // In the script.
    {
      script: shop("maybeUser, log") + `const clear = () => { maybeUser.value = undefined; };\nconst run = () => { if (maybeUser.value) { clear(); log(«maybeUser.value».name); } };`,
      template: `<p @click="run" />`,
    },
    {
      script: shop("user, log") + `const shout = (text: string) => { log(text.toUpperCase()); };`,
      template: `<p @click="() => { if (user.nickname !== undefined) { shout('a'); log(user.nickname.trim()); } }" />`,
    },
  ],
  "pure-modules": [
    // A template runs when it is shown, and not on import.
    { script: shop("log, now"), template: `<p :title="now().toString()" @click="log(1)">{{ new Date() }} {{ Math.random() }}</p>` },
  ],
};

/** Mistakes that nothing finds yet. If one of these is found, move it up. */
export const missing = {
  // A template reads names of the script from an object that the content mapper makes, whose properties have no tags.
  "no-deprecated": [{ script: `/** @deprecated */\nconst old = () => 1;`, template: `<p>{{ «old»() }}</p>` }],
  // What is only shown is not in the code that the content mapper makes of `{{ log(1) }}`.
  "no-confusing-void-expression": [{ script: shop("log"), template: `<p>{{ «log(1)» }}</p>` }],
  // The value of a ref in a template, which is `maybeUser.value` in a script.
  "no-unsafe-narrowing": [
    {
      script: shop("maybeUser, log") + `const clear = () => { maybeUser.value = undefined; };`,
      template: `<p @click="() => { if (maybeUser !== undefined) { clear(); log(«maybeUser».name); } }" />`,
    },
  ],
  "no-unsafe-mutation": [
    // The component adds a cat to its list.
    { script: `import AnimalList from "./AnimalList.vue";\n${from("animals", "dogs")}`, template: `<AnimalList :animals="«dogs»" />` },
  ],
};
