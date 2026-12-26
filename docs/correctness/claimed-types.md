# Types that you claim

Some libraries let you choose the type of what they return, although nothing checks it. `no-unsafe-type-argument` reports that:

```ts
// In axios: get<T>(url: string): Promise<{ data: T; ... }>
const { data } = await axios.get<User>("/user"); // Error: nothing checks that this is a `User`.

const { data } = await axios.get<unknown>("/user");
if (isUser(data)) show(data); // Fine
```

This is the same as `data as User`. Types are gone when the program runs, so `get<User>("/user")` and `get<string>("/user")` are the same call, and no function can return the right thing for both. A type that is only expected, as in `const user: User = get("/user")`, is an error too, because TypeScript then chooses it for you.

Fine is everything that can be true:

- `unknown`, `void`, and what the library itself says: `getConfig()` for `getConfig<T = Config>(): T`. Then the library claims it, and not you.
- A function that gets something with that type, such as a schema or a callback: `parse<User>(userSchema, data)`.
- A result that can be there without such a value: `useState<User>()` can give `undefined`, and `new Set<User>()` is empty.

In your own code, the error is where such a function is written: `no-unsafe-type-parameter`, or `no-assertion` inside of it.

It does not find everything:

- Results that can be `null` or `undefined`, as in `document.querySelector<HTMLInputElement>("input")`, and lists, as in `findAll<User>()`. The type of the function can be true, although the value may still be something else.
- Functions where the type is also in an argument that says nothing about the value, or only in what a callback gets, as in `listen<User>("login", user => ...)`.
- Values that a method of the result gives later, as in `http.get<User>(url).subscribe(...)` in Angular.
- What is more than four steps inside of the result.
