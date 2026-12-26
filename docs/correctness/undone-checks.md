# Invalidated checks

After a check, TypeScript assumes that a value stays the same until it is assigned in the same function. It does not notice when another function changes the value:

```ts
const clearName = (user: User) => { user.name = undefined };

if (user.name !== undefined) {
  clearName(user);
  user.name.length; // Accepted by TypeScript, but fails
}
```

`no-unsafe-narrowing` reports the last line, and names the call that changed the value:

```
`clearName(user)` (line 4) may have changed `user.name`, in `user.name = undefined` (src/user.ts:1), so the check on line 3 no longer counts. Here, `user.name` can be `string | undefined`. Check `user.name` again after the call, or save it before the call and use that: `const name = user.name`.
```

There are two ways to fix the error:

```ts
// Use the value after the call: check it again
clearName(user);
user.name?.length;

// Use the value before the call: store it in a constant
const { name } = user;
if (name !== undefined) {
  clearName(user);
  name.length;
}
```

`no-unnecessary-condition` accepts the second check.

The call itself is not an error, and neither is a function that changes only other properties, or that assigns a value of the narrowed type. The rule also covers:

- methods, such as `this.logout()` after `if (this.user)`, and `list.shift()` after `if (list[0])`
- functions that reassign an outer variable, and callbacks that run immediately, as in `forEach`
- discriminant properties, such as `shape.kind`
- the awaited call itself, if it changes the value

## `await`

Other code, such as a click handler, can run while a function awaits. The rule therefore also reports a value that is checked before an `await` and used after it:

```ts
const logOut = () => { session.user = undefined };

if (session.user !== undefined) {
  await save();
  session.user.name; // `logOut` may have run
}
```

This is reported if any code in the project assigns a value that the check excluded, whether or not that code can run at that moment. These are accepted:

- constants, and variables that only the awaiting function assigns
- objects created in the function and not shared before the `await`
- properties to which no code in the project assigns such a value

In the last case, a library could still change the property. Reporting this would raise the number of errors in 14 packages, with about 8,000 uses of `await`, from 11 to about 60. If you check such a property again after an `await`, as in `if (signal.aborted) return`, `no-unnecessary-condition` accepts it.

## Limitations

The rule does not detect changes made:

- by functions that cannot be followed, such as those of libraries. Reporting these calls produced about 190 additional errors in 25 popular packages, nearly all of them false
- by a second, concurrent run of the same function, if only that function changes the value
- during a `yield` in a generator
- by code that runs later, such as a `setTimeout` callback, without an `await` in between
- through another reference to the same object, as in `const same = user; clearName(same)`
- by getters and setters
- to refs in Vue templates, as in `v-if="user"`. In scripts, `user.value` is checked. With `--tsc`, [files read by a content mapper](../frameworks/content-mappers.md) are not checked

The rule also cannot use a return value as evidence. If `remove(user)` returns `false` when it changed nothing, using `user.name` after `if (!remove(user))` is still an error.
