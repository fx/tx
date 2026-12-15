# 0073: Let a Plugin Allow Any Origin

## Summary

Let every capability that takes an origin list also be declared as `true`, allowing every origin a list for it could name: `fetch`, streamed requests included, any `http` or `https` origin; and `images`, which [0072](./0072-show-remote-images.md) adds, any `https` origin. The origin list stays the default and the first form the manual shows. Everything but where the plugin may reach stays as it is for a list: what is sent, what is refused before anything is sent, the bounds, the redirect rule on the web, and the browser's cross-origin rules. The approval of a list still shows every declared origin, and the approval of `true` says plainly which addresses the plugin can then reach — for `fetch`, any address, and for `images`, any `https` address, including addresses on the user's own machine and network in both; a list replaced by `true` is a wider declaration that withholds the plugin until approved, and `true` replaced by a list needs nothing. Implements the origin-list rules, the member shapes and the any-origin scenarios of [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities), what [Plugin System: Approval](../specs/plugin-system/index.md#approval) shows for `true` and its widening rule, and the matching bullet of the Plugin System's Constraints.

**Spec:** [Plugin System](../specs/plugin-system/)
**Status:** complete
**Depends On:** 0053, 0065

## Motivation

- A plugin that reaches whatever its user points it at — a feed reader, a client for a service the user hosts at an address only they know, a screen that shows the pictures a message links to — cannot list its origins in advance. With only a list it must ship a guess, or ask the user to edit its manifest.
- The maintainer asked that a plugin be able to open its origins up entirely when it needs to, while declaring a list stays the default, so that the secure form is the ordinary one and the open form is explicit and visible on the approval.
- Two capabilities take origins once [0072](./0072-show-remote-images.md) lands. One spelling for both keeps the manifest and its validation uniform.

## Requirements

### Testing Requirements

This change MUST satisfy the project's standing testing rules (see [Architecture: Development Conventions](../specs/architecture/index.md#development-conventions), [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) and [Architecture: Continuous Integration](../specs/architecture/index.md#continuous-integration)). CI enforces these as merge gates:

- New observable behavior MUST have automated tests; behavior that differs between the desktop and web targets MUST be tested on both, and the web target MUST be tested through the built bundle in a real browser engine, under WebGPU and under WebGL 2.
- Line and function coverage MUST be 100% for code that does not depend on a window, a GPU or a browser; every exclusion MUST be listed in configuration with its reason.
- `fetch` declared as `true` MUST be tested granting a request to an origin no list names, plain and streamed, and still refusing what was not declared or not approved, a URL that is not `http` or `https`, and a URL with credentials; and, on the web, still failing on a redirect and on a response the browser's cross-origin rules block.
- A test MUST NOT send a request off the machine: every origin a test requests is served on the loopback interface by the test's own server.
- Source MUST carry no comments, MUST be formatted, and MUST pass its compiler and linter with every diagnostic an error. An exception MUST take the form [Architecture: Linting and Comments](../specs/architecture/index.md#linting-and-comments) allows, and a pull request that adds one MUST say so in its description.
- A review finding that a lint rule can express MUST be closed by adding the rule in the pull request that fixes it, along with the fix for every instance the rule reports.
- Committed tests MUST NOT be focused, and MUST NOT be ignored without a reason the test tool records.
- Every new file MUST be classified in `lint/files.toml`.
- The `mise` validation task MUST pass locally, and CI runs the same task.

Skipping or weakening any of these rules to land the PR MUST be treated as a bug in the PR, not in the rule.

### Functional requirements

The member shapes, the origin-list bullet, the `fetch` bullet and the any-origin scenarios of [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities), [Plugin System: Streamed Responses](../specs/plugin-system/index.md#streamed-responses), what [Plugin System: Approval](../specs/plugin-system/index.md#approval) shows and its widening rule and scenarios, and the Constraints bullet on approving any origin own the behavior this change implements. Those requirements and their scenarios are this change's acceptance criteria and are NOT restated here. What implementing them requires of this change:

- `tx-market` MUST represent a capability's origins as one type that is either a list or any origin, used by `fetch` now and by `images` when [0072](./0072-show-remote-images.md) adds it, so that both read, record, compare and show origins through the same code. It MUST read `true` as any origin and refuse `false` and every other non-list shape, as it refuses them today.
- The approval record MUST hold `true` for a capability approved as any origin. Comparing a declaration with a record MUST treat any origin as covering every list and no list as covering any origin, so that a list replaced by `true` is shown as new and withholds the plugin, and `true` replaced by a list needs no approval. A record written before this change, holding a list, MUST read as it did.
- `tx-market` MUST show `fetch` declared as `true` on every approval request as `fetch: send HTTP requests to any address, including ones on your own machine and network`, marked new when the declaration widens to it, and MUST show it the same way in the reach of a plugin that is used. `fetch` declared as a list keeps the line it has, followed by every declared origin.
- `tx-plugin`'s grant MUST carry any origin as such, and the gate MUST check a request's origin against it, and each redirect's on the desktop, through the one function that checks origins today, so that a streamed request and a plain one are judged alike and no other rule of `fetch` changes.
- `plugins/api/tx.d.ts` needs no change: the manifest is not declared there.
- The demonstration marketplace MUST declare `fetch` as `true` for one plugin, which requests an address the user types and shows the status or the refusal, while its other plugins keep their origin lists.
- `docs/manual/plugins.md` MUST describe `true` for `fetch` after the origin list, as the form for a plugin that cannot know its origins, what it allows and what stays the same, its approval line beside the list's, which shows every declared origin, that it is a wider declaration than any list, and that approving it lets the plugin reach the user's own machine and network.

## Design

### Approach

Today a declared and a granted `fetch` are each a list of origins, and the gate checks a request's origin, and each redirect's, against the list. This change replaces the list, in the manifest, the record and the grant, with a type that is a list or any origin, and makes the one origin check answer yes for any origin of the allowed schemes when the grant is any origin. Every other step of a request is untouched, so the rules that hold for a list hold for `true` because they run unchanged. [0072](./0072-show-remote-images.md) then declares `images` with the same type.

### Decisions

- **Decision**: Any origin is spelled `true`, for every capability that takes an origin list.
  - **Why**: `true` is how the manifest already says that a capability without a list is declared in full, so a capability with a list declared in full reads the same way, and one spelling covers `fetch`, `images` and any later capability that takes origins. It cannot be mixed with origins or made partial, so its meaning needs no further rule.
  - **Alternatives considered**: `["*"]`, a wildcard inside the list, which invites lists that mix it with origins and partial patterns such as `https://*.example.com`, each needing a rule, and which today is simply an invalid origin; a string such as `"*"` or `"any"`, a third shape for one member beside the flag and the list; a separate member such as `fetchAny`, which doubles every capability that takes origins.
- **Decision**: Any origin covers exactly what a list for that capability could name: for `fetch`, every `http` and `https` origin; for `images`, every `https` origin.
  - **Why**: The maintainer asked that opening up change where a plugin may reach, not what may be reached by what means. Keeping the schemes means a plugin declared as `true` can do nothing a plugin with a long enough list could not.
  - **Alternatives considered**: Letting `true` widen the schemes as well, which turns one decision about reach into a second, unrequested one about protocols.
- **Decision**: Every rule other than the origin check is the same for `true` as for a list: no cookies, stored credentials or identifying headers; the refusal of a URL with credentials or another scheme; the bounds; on the desktop, redirects followed when each hop is allowed, which is every hop of an allowed scheme; on the web, no redirect followed and the browser's cross-origin rules.
  - **Why**: These guard against the extremely stupid whatever the reach, which is the host's whole job under [Architecture: Trust Posture](../specs/architecture/index.md#trust-posture). Implementing `true` inside the one origin check is what guarantees it: no other step knows the difference.
  - **Alternatives considered**: Following no redirect on the desktop for `true`, which makes the open form follow less than a list that happens to name the redirect's origin.
- **Decision**: The approval line for `fetch` as `true` is `fetch: send HTTP requests to any address, including ones on your own machine and network`; for `images`, [0072](./0072-show-remote-images.md) gives `images: load and show pictures from any https address, including ones on your own machine and network`.
  - **Why**: The maintainer asked that the approval say plainly that the plugin may reach any address, which for each capability means every address of the schemes it allows: any address for `fetch`, any `https` address for `images`. What a user is least likely to infer from "any address" is that it includes services on their own machine and network, such as a router's page or a development server, so the line says so. It keeps the shape of the other lines: the capability's name, then what it lets the plugin do.
  - **Alternatives considered**: `fetch: send HTTP requests to any origin`, which uses a word many users do not know; a warning in capitals, which the trust posture's refusal to second-guess the user's choice rules out.
- **Decision**: A list replaced by `true` is a wider declaration, and `true` replaced by a list only removes.
  - **Why**: Any origin covers every list, so moving to it widens what the plugin can reach and must be approved, while moving back narrows it, which [Plugin System: Approval](../specs/plugin-system/index.md#approval) already lets happen without asking.
  - **Alternatives considered**: Treating any change between the two forms as new, which asks the user to approve a narrowing.

### Non-Goals

- Wildcards inside an origin list, or patterns over hosts.
- Widening the schemes a capability allows.
- Any change to what a request sends, its bounds, its redirect rule on the web, or the browser's cross-origin rules.
- The `images` capability itself, which [0072](./0072-show-remote-images.md) adds.

## Tasks

- [x] Origins in `tx-market`
  - [x] One origins type, a list or any origin, for `fetch`; read `true`, refuse `false` and every other non-list shape; record `true`; compare any origin as covering every list and no list as covering it; read records written before the change; show the any-origin approval line, marked new when the declaration widens, and in a used plugin's reach; manifest, record, comparison and approval tests
- [x] The grant and the gate in `tx-plugin`
  - [x] Carry any origin in the grant and answer the one origin check for every `http` and `https` origin under it, for the request and each redirect on the desktop, plain and streamed; refusal tests that a URL with credentials, another scheme, an undeclared and an unapproved `fetch` are still refused, and that no cookie, credential or identifying header is sent
  - [x] Browser scenarios under WebGPU and WebGL 2 against the loopback server: a plain and a streamed request to an origin no list names, a redirect still failing, and a response without cross-origin permission still blocked
- [x] Demonstration and manual
  - [x] Declare `fetch` as `true` for one demonstration plugin that requests an address the user types and shows the status or the refusal
  - [x] Describe `true` for origin lists in `docs/manual/plugins.md`, after the list, with the approval line of each form
  - [x] Classify every new file in `lint/files.toml`, and re-record `web/size.json` if the bundle grows, saying so in the pull request

## Open Questions

None.

## Shared Sections

This change adds the origin-list bullet and the any-origin scenarios to [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities), changes its member shapes, what [Plugin System: Approval](../specs/plugin-system/index.md#approval) shows and its widening rule, and adds a bullet to the Plugin System's Constraints, a design section and a changelog row. [0072](./0072-show-remote-images.md) adds `images` to the same member list and approval text, and depends on this change; [0065](./0065-stream-fetch-responses.md), which is complete, added the streamed requests this change's tests exercise.

## References

- Spec: [Plugin System: Capabilities](../specs/plugin-system/index.md#capabilities), [Plugin System: Approval](../specs/plugin-system/index.md#approval), [Architecture: Trust Posture](../specs/architecture/index.md#trust-posture)
- Related changes: [0053-grant-declared-capabilities](./0053-grant-declared-capabilities.md), [0065-stream-fetch-responses](./0065-stream-fetch-responses.md), [0072-show-remote-images](./0072-show-remote-images.md)
