# Computed properties

TypeScript does not check the value of a property whose key is known only at run time. `no-unsafe-property-value` does:

```ts
type Form = { name: string; age: number };

const update = (form: Form, key: keyof Form, value: string): Form =>
  ({ ...form, [key]: value }); // Error: `key` can be `age`, which has the type `number`, but this value has the type `string`

update(form, "age", "old").age.toFixed(); // Crashes
```

Derive the type of the value from the key:

```ts
const update = <K extends keyof Form>(form: Form, key: K, value: Form[K]): Form =>
  ({ ...form, [key]: value });

update(form, "age", "old"); // Reported by TypeScript
```

The rule accepts:

- a value that matches every property that the key can name
- a value from the same source as the key, as in `[key]: other[key]`, or `[change.key]: change.value` if each member of the union has both
- a property that a later one always overwrites

A key of the type `string` can name any property. If the type has an index signature, such as `[name: string]: Style`, the key is assumed to name none of the declared properties.

The rule also checks `Object.assign`, for which TypeScript does not compare the types:

```ts
Object.assign(form, { age: "old" }); // Error: This gives `age` a value of the type `string`, but it has the type `number`
```

## Limitations

The rule does not detect:

- a call with a key and a value that [do not belong together](./known-exceptions.md#unrelated-key-and-value)
- an object such as `{ [key]: value }` that is stored in a variable before it is given a type
- keys with a template literal type, such as `` `on${string}` ``
- `Object.assign` with spread arguments (`...sources`), or with a value of a type such as `Record<string, string>` for an object with other properties
