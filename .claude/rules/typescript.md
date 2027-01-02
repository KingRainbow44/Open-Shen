---
paths:
  - "**/*.ts"
  - "**/*.tsx"
  - "**/*.js"
  - "**/*.jsx"
  - "**/*.mjs"
  - "**/*.cjs"
  - "**/package.json"
  - "**/tsconfig*.json"
  - "**/.prettierrc*"
---

# TypeScript and JavaScript code standards

Comment rules live in `comments.md` and blank-line rules in `whitespace.md`; both apply in
full. TypeScript has two uses in this repository: scripts under `tools/` (build helpers, data
converters, one-off tools), and the plugin SDK's guest package and example under
`src/open-shen-plugin-sdk/`. There is no TypeScript service or UI. The guest package is a public
API for plugin authors, so a change to its exports can break their plugins.

## Formatting

Formatting is Prettier's job, never a human's. The house config lives in `.prettierrc.json` at
the repository root. If it doesn't exist yet, the first script to land creates it with exactly
this, and nothing overrides it per folder:

```json
{
    "tabWidth": 4,
    "useTabs": false,
    "semi": true,
    "singleQuote": false,
    "jsxSingleQuote": false,
    "arrowParens": "always",
    "bracketSpacing": true,
    "trailingComma": "none",
    "endOfLine": "lf"
}
```

- Projects that sort imports use `@trivago/prettier-plugin-sort-imports` with an explicit
  `importOrder`. Don't reorder imports by hand around it.
- The editor soft margin is 80 for JS/TS. Prettier's `printWidth` decides the wrap; don't fight it.
- Formatting-only changes go in their own `chore:` commit (see `commits.md`).

### Gate

Every change must pass, locally, before it's committed or reported as done. CI doesn't run this
gate, so nothing catches a skipped one. Run it from the folder holding the package's
`package.json`, with whichever runner its lockfile names:

```sh
prettier --check .
tsc --noEmit
```

Then the package's `test` script, if it has tests.

## Language

- **TypeScript over JavaScript** for anything new. Plain `.js` only where a tool demands it
  (config files that can't be `.ts`).
- `strict: true` in `tsconfig.json`. No `any`; use `unknown` and narrow it. A forced `as` cast
  needs a one-line comment naming why the type system can't see it.
- `const` by default, `let` only when reassigned, never `var`.
- `===` and `!==` only.
- Prefer `type` aliases and `interface`s that describe data; no classes with instance state for
  plain data.
- Use the language: optional chaining, nullish coalescing (`??`, not `||` when `0` or `""` is
  valid), destructuring where it reads cleaner, template literals over concatenation.
- Prefer `async`/`await` over raw `.then` chains. Every promise is awaited, returned or explicitly
  handed off; no floating promises.
- Named exports for everything except a module whose single job is one default thing.

## Comment forms

The general rules (short, few and far between, step comments where the logic earns them,
examples and formats welcome) come from `comments.md`. TypeScript adds these forms:

- **`/** ... */`** for exported symbols that need a contract: a summary line, and details below
  it as `comments.md` describes. `//` for a note inside a function, one line.
- **No `@param`, `@returns`, `@throws` or `@example` tags** restating what the types already say.
  Fold a non-obvious fact into the summary.
- **No multi-paragraph TSDoc, even on a real hazard.** Name the hazard in one detail line. "Running this
  against a live database wipes it." is the whole comment a production incident earns.
- **`{@link X}`** for cross-references, when one helps.

## Readable structure

Fewer lines isn't the goal; a stranger reading top to bottom is.

- **A chained builder with nested lambdas, tuples or ternaries becomes a named function** with
  plain loops and `if`s. Short, obvious chains (`.filter(...).map(...)`) stay.
- **One job per file.** Data loading, persistence, wire formats and generic helpers move out of a
  feature into modules named for them. A private helper called `csv`, `ids` or `add` inside a
  feature is the tell.
- **Names spell the thing out.** `deltaRevision`, not `drev`.
- **Magic indices become named constants; string-encoded keys become typed fields.** A
  `` `group\t${name}` `` key sliced back apart later becomes an object.
- **No nested ternaries.** One level, or an `if`.
- **Early returns** over nested `if` blocks.
- **No speculative abstraction.** No interface with one implementation, no factory for one
  product, no options object for a value that never changes.

## Tests

- Test names describe the property in a full sentence:
  `it("rejects a row whose id is already taken")`.
- Fake timers for anything with a timeout or TTL; never real sleeps.
- Non-trivial logic (a parser, a money or auth path, a state machine) leaves at least one test
  behind.
