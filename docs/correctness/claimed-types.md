# Unchecked type arguments

Some library functions let the caller choose the type of the result without checking it. `no-unsafe-type-argument` reports these calls:

```ts
// In axios: get<T>(url: string): Promise<{ data: T; ... }>
const { data } = await axios.get<User>("/user"); // Error: nothing checks that this is a `User`

const { data } = await axios.get<unknown>("/user");
if (isUser(data)) show(data); // OK
```

The call is equivalent to `data as User`. Types do not exist at run time, so `get<User>("/user")` and `get<string>("/user")` are the same call. An inferred type argument, as in `const user: User = get("/user")`, is also an error.

These are accepted:

- `unknown`, `void`, and the default of the library, as in `getConfig()` for `getConfig<T = Config>(): T`.
- Calls with an argument of that type, such as a schema or a callback: `parse<User>(userSchema, data)`.
- Results that are valid without such a value: `useState<User>()` can return `undefined`, and `new Set<User>()` is empty.

In your own code, `no-unsafe-type-parameter` or `no-assertion` reports the function itself.

## Limitations

The rule does not report:

- results that can be `null` or `undefined`, as in `document.querySelector<HTMLInputElement>("input")`, and arrays, as in `findAll<User>()`
- functions whose type parameter also occurs in an unrelated argument, or only in the argument of a callback, as in `listen<User>("login", user => ...)`
- values that a method of the result returns later, as in `http.get<User>(url).subscribe(...)` in Angular
- types nested more than four levels deep in the result
