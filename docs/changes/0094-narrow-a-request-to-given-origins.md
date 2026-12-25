# 0094: Narrow a Request to Given Origins

## Summary

Add `origins` to a `fetch` request: the origins that one request may reach, out of those the plugin is approved for. The host holds the URL and every redirect it follows to them. Implements the `origins` rules of [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities), which now also state what happens to a request's credentials when a redirect changes origin.

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** draft
**Depends On:** 0065, 0073

## Motivation

- A plugin that fetches for someone else, such as a relay, a proxy or a feed reader opening addresses its user types, is approved for more origins than one particular request should reach.
- The plugin can check the URL it is given, but not a redirect. On the desktop the host follows redirects itself, wherever the plugin's declaration allows. With `fetch` declared as `true` that is any address, the user's own network included.
- The host drops the usual credential headers when a redirect changes origin, but it cannot know that a header such as `x-api-key` holds one. The plugin has no way to keep such a request where it belongs.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and web targets MUST be tested on both, and the web target MUST be tested through the built bundle in a real browser engine.
- `origins` MUST be tested, plain and streamed, with a URL outside it, an origin the plugin did not declare, an empty list, an element that is not an origin, a value that is not an array, and an origin that differs only in the case of its host or in naming the default port. On the desktop it MUST also be tested with a redirect inside it, a redirect outside it under `fetch` declared as `true`, and a credential in a header of the plugin's own across an allowed redirect; on the web, with a redirect inside it, which still fails.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

- `origins` MUST behave as [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities) states.

## Design

The gate that checks a request's origin against the plugin's grant also takes the request's `origins`, and checks them after the grant. The desktop asks the same gate before the request and before each redirect, plain or streamed, so both are covered by one check. The web asks it once, for the URL, and passes one more argument; a redirect there fails as it does today, because a page cannot see where it leads. An origin the grant allows and the request does not, whether `origins` is empty or names others, is refused with `tx.fetch is refused: <origin> is not one of the origins given for this request`. Without a `fetch` grant, or for an origin the plugin did not declare, the existing refusals stand.

The shape of `origins` is checked in the isolate, where the rest of the request's shape is checked today, in code both targets share.

This is one pull request. The rule lives in shared code, and neither target adds significant code of its own.

### Decisions

- **The host checks, not the plugin.** An option that hands redirects back to the plugin was rejected. The plugin would have to resolve a relative location with no URL parser in the isolate, and repeat the host's rules on the method, the body and the headers. A mistake there would let through the request the check was meant to stop. The host already has the loop and the check.
- **`origins` only narrows.** It cannot add an origin, so what a user approves, and the text that asks them, stay the same.
- **An empty list refuses every URL.** A plugin that computes the list and finds nothing allowed gets no request, rather than an unrestricted one.

### Non-Goals

- Limiting a request's methods or paths.
- Telling the plugin which redirects were followed.
- Narrowing `images`.
- Changing which headers are dropped when a redirect changes origin.

## Tasks

- [ ] Desktop and web: `origins` on a `fetch` request
  - [ ] Check its shape in the isolate, and its origins in the shared gate, for the URL on both targets and for each redirect on the desktop, with tests on both
  - [ ] Declare it in `plugins/api/tx.d.ts`
  - [ ] Describe it in the `fetch` section of `docs/manual/plugins.md`, with the headers dropped when a redirect changes origin and the advice for a credential in any other header

## Open Questions

None.

## References

- Spec: [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities), [Plugin System: Streamed Responses](../specs/plugin-system/index.md#streamed-responses)
- Related changes: [0053-grant-declared-capabilities](./0053-grant-declared-capabilities.md), [0065-stream-fetch-responses](./0065-stream-fetch-responses.md), [0073-let-a-plugin-allow-any-origin](./0073-let-a-plugin-allow-any-origin.md)
