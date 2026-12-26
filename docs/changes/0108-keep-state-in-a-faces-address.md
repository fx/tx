# 0108: Keep State in a Face's Address

## Summary

Give `tx:web` the hook `useQuery`, which reads the query of the address and draws the component again when it changes, and give `href` and `navigate` the option `query`, which writes one that stays readable and is read back exactly. `navigate` also gets `keepScroll`, so that a face can rewrite its address while the user types. Implements the amended [Web Faces: Writing a Face](../specs/web-faces/index.md#writing-a-face).

**Spec:** [Web Faces](../specs/web-faces/)
**Status:** complete
**Depends On:** 0097

## Motivation

- A filter, a sort order or an open tab belongs in the address, so that it is still there after a reload and goes along with a link. As arguments they would need a fixed order and a place for each that is not set.
- A face can read `location.search`, but a component behind a `memo` is not drawn again when it changes, and `href` and `navigate` drop the query.
- A face that writes the query by itself has to choose an escaping. `URLSearchParams` writes `work/urgent` as `work%2Furgent`, and replaces half of a surrogate pair without saying so.
- `navigate` always goes to the top of the page, so a field that keeps its text in the address moves away from the user at every key.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests, run in a browser against `tx web` as those of [0097](./0097-serve-web-faces.md) are. Coverage does not count TypeScript, so this list names what MUST be tested.
- Round trips, after `navigate` and after loading the address: every ASCII character, `=`, `+`, `&`, `%` and `#` in names and values, an empty name, an empty value, repeated names and their order, a leading `?`, text that is not ASCII. The exact text of addresses; no `?` without pairs.
- A `URLSearchParams`, a `Map`, an array and an iterator as `query`; the plugin as a string, as an option and as `""`; half of a surrogate pair in a name and in a value, for `href` and `navigate`, with the address unmoved.
- Drawing again through `navigate`, a followed link, back and forward, below a `memo` and below `pages`; the same object when only the arguments change, a new one when the query changes, and one component's change to its object not seen by another.
- `keepScroll` with a new entry and with `replace`; the top without it and for a link; back to the earlier position; the address already shown, with and without it; a face that changed the address by itself; another plugin's page, also when the face has already put its address in place.
- Key presses in the middle of a field that rewrites the address at each change: the text, the scroll position, the focus and the caret.
- The manual's example MUST be type-checked and run as it is printed, with its pause, and with back and forward while text is not yet written.
- The existing tests of addresses and links MUST pass with what they assert unchanged.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- `href`, `navigate` and `useQuery` MUST behave as [Web Faces: Writing a Face](../specs/web-faces/index.md#writing-a-face) states.
- A face that uses none of `query`, `keepScroll` and `useQuery` MUST behave as before.

## Design

The shell renders the face inside a React context that holds the text of the query, set in the same render as `args`. `useQuery` reads the context and makes a `URLSearchParams` of the text, once for each text. The text is compared by value, so a change of the arguments alone draws no component that only reads the query.

`href` percent-encodes each name and value as `encodeURIComponent` does. It then writes back the characters that need no escape in a query, writes a space as `+`, and escapes `'`, which browsers escape in a query themselves. `[`, `]`, `{`, `}`, `|`, `\`, `^` and the backtick stay escaped, because RFC 3986 does not allow them in a query.

With `keepScroll`, `navigate` leaves out the step that goes to the top, for an address of the same plugin. The browser itself may still move the page when the new content is too short for the position. For the address already shown, if it is one of the same plugin, it only draws the face, and only if that address has not been drawn yet. For an address of another plugin the page is loaded and the option has no effect.

### Decisions

- **A hook, not a prop.** Rejected: giving the face a prop `query` beside `args`. A face that wraps `pages` and forgets to hand the prop on would silently lose its state, and every component between would have to pass it down.
- **Pairs, not an object.** Rejected: `{ tag: "work" }`, because an object cannot repeat a name. A `URLSearchParams`, a `Map` and the entries of an object are all pairs already.
- **An object for each component, the same until the query changes.** `URLSearchParams` can be changed, so a shared one would let one component change what another reads. A new one in each render could not be among the `deps` of an effect.
- **An exact refusal.** Half of a surrogate pair is refused, as in an argument, because the browser would replace it and the face would read back something else.
- **`keepScroll` is asked for.** Rejected: implying it by `replace`. A face that replaces an address with that of another page, as after creating an item, wants that page's top, and faces written before rely on it.
- **With `keepScroll`, the address already shown is not loaded again.** A field may write the text it already wrote, and a page load would then lose the focus and what was typed. This holds for an address of the same plugin; another plugin's page is always loaded. Without `keepScroll`, `navigate` loads the page as before, since faces may use that to load it again.
- **The second parameter of `href` is widened.** It stays the plugin's name or becomes an object, so no call changes. Accepted: a wrapper typed `typeof href` that takes its second parameter for a string no longer type-checks and has to be changed. Rejected: a third parameter, which would need `undefined` in the second place for most calls.
- **Spellings are not made equal.** `?tag=a%2Fb` and `?tag=a/b` read the same but are two addresses, as they are for the browser. `navigate` from one to the other therefore changes the address.

### Non-Goals

- Links that keep the scroll position. A followed link starts at the top.
- A form of `navigate` relative to the address shown. A link such as `<a href="?tag=home">` already changes only the query.
- Trying again after the browser ignored a change of the address because there were too many. The manual says to write the address when typing pauses.

## Tasks

- [x] `useQuery`, `query` and `keepScroll` in `tx:web` with their declarations; their browser tests; the spec, and the manual's account of state in the address with a field as its example

## Open Questions

None.

## References

- Spec: [Web Faces: Writing a Face](../specs/web-faces/index.md#writing-a-face), [Web Faces: Why Arguments Are the Path](../specs/web-faces/index.md#why-arguments-are-the-path)
- Related changes: [0097-serve-web-faces](./0097-serve-web-faces.md)
- [RFC 3986: Query](https://www.rfc-editor.org/rfc/rfc3986#section-3.4)
- [URL Standard: `URLSearchParams`](https://url.spec.whatwg.org/#interface-urlsearchparams)
