# Checks that a function or an `await` undoes

After a check, TypeScript believes that a value stays the same until something is assigned to it right there. It does not notice when a function changes the value:

```ts
const clearName = (user: User) => { user.name = undefined };

if (user.name !== undefined) {
  clearName(user);
  user.name.length; // TypeScript accepts this, but it fails
}
```

`no-unsafe-narrowing` reports the last line, and says which call changed the value, where, and what to do:

```
`clearName(user)` (line 4) may have changed `user.name`, in `user.name = undefined` (src/user.ts:1), so the check on line 3 no longer counts. Here, `user.name` can be `string | undefined`. Check `user.name` again after the call, or save it before the call and use that: `const name = user.name`.
```

There are two ways to fix it:

```ts
// Check again, if you want the name as it is after the call. Any kind of check works.
clearName(user);
user.name?.length;

// Save it first, if you want the name from before the call.
const { name } = user;
if (name !== undefined) {
  clearName(user);
  name.length;
}
```

After such a call, `no-unnecessary-condition` accepts the second check too.

The call itself is fine, and so is a function that only changes other properties, or that puts a value of the type that was checked. The rule also finds:

- methods, such as `this.logout()` after `if (this.user)`, and `list.shift()` after `if (list[0])`
- functions that change a variable outside of them, and callbacks that run right away, as in `forEach`
- properties that tell the type of an object, such as `shape.kind`
- what an `await` waits for, if that is the call that changes the value

## During an `await`

While a function waits, other code can run, such as a click handler. So the same goes for a check before an `await` and a use after it:

```ts
const logOut = () => { session.user = undefined };

if (session.user !== undefined) {
  await save();
  session.user.name; // `logOut` could have run
}
```

The fixes are the same: check again after the `await`, or save the value in a `const` before it. The rule reports this if some code in the project sets the variable or property to a value that the check ruled out. It does not matter if that code can really run at that moment, since nobody can know. These are fine:

- a `const`, and a variable that only the waiting function itself sets
- an object that was created in the function, and that nothing else got before the `await`
- a property that no code in the project changes in that way

For that last one, something else could still change it, such as a library. On the code of 14 packages with about 8,000 uses of `await`, reporting that too would give about 60 errors instead of 11. But `no-unnecessary-condition` accepts it if you check such a property again after an `await`, as in `if (signal.aborted) return`.

## What it does not find

It does not find everything:

- **Functions that cannot be followed**, such as those of a library. On the code of 25 popular packages, reporting those too gave about 190 further errors, and nearly all of the functions only read the value.
- **The same function running twice at once**, if only that function changes the value.
- **Generators**, where other code runs during a `yield`.
- **Code that runs later**, as in `setTimeout`, if there is no `await` in between.
- **Another name for the same object**, as in `const same = user; clearName(same)`.
- **Getters and setters** that change something.
- **Refs in templates of Vue**, as in `v-if="user"`. In scripts, `user.value` is checked. With `--tsc`, nothing in [files that a content mapper reads](../frameworks/vue.md) is.

It also cannot know that a result tells whether something changed. If `remove(user)` returns `false` when it changed nothing, a use of `user.name` after `if (!remove(user))` is still an error.
