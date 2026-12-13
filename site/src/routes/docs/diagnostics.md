---
title: Compiler diagnostics
description: Every error the Perk compiler can report, what causes it, and how to fix it.
section: Reference
order: 601
---

The compiler stops at the first problem in a page and reports it in rustc style: the message, the file, line and column, the source line with a caret, and sometimes a `help:` line. When you build through `build.rs`, every failing page is reported and the build exits with status 1.

```text
error: loose equality is not supported
 --> src/routes/counter.perk:4:12
  |
4 | {#if count == 0}<p>Nothing yet.</p>{/if}
  |            ^
  = help: use `===` or `!==`
```

The samples on this page are real. Each one marked as failing is fed to the compiler when this site is built, and the output under it is the compiler's own text.

> [!NOTE]
> Diagnostics come from four stages, in this order: parsing the markup (`parse.rs`), parsing template expressions (`expr.rs`), reading the page `<script>` (`script.rs`), and generating code (`codegen.rs`). Errors that rustc reports in the generated code, such as a missing field on a view struct, are listed at the end under [Errors from rustc](#errors-from-rustc).

## Expressions

Template expressions run in Rust on the server and in JavaScript in the browser, so the language is small: field reads, `.length`, string, number, boolean and `null` literals, `!`, `&&`, `||`, `===`, `!==`, `<`, `<=`, `>`, `>=` and parentheses. See [Expressions](/docs/expressions/).

### Calls

```perk fail title=joined.perk
<script>
  import { account } from "$sources";
</script>
<DataSource source={account} load="server" let:data>
  <h1>Joined {formatDate(data.joined)}</h1>
</DataSource>
```

Any call, including a method call such as `data.name.toUpperCase()`, is rejected because the Rust renderer cannot run it and still promise the same text as the browser. **Fix:** compute the value in the source's resolver and expose it as a field on the view, then read the field.

### Loose equality

```perk fail title=counter.perk
<script>
  let count = $state(0);
</script>
{#if count == 0}<p>Nothing yet.</p>{/if}
```

`==` and `!=` are rejected because their coercion rules are not implemented in Rust. **Fix:** use `===` or `!==`.

### Other expression errors

| Message | Cause | Fix |
|---|---|---|
| `` `X` is not supported in a template expression `` | A character outside the language, such as `+`, `-`, `?`, `[`, `` ` `` or `;`. A leading minus sign counts, so `-1` is rejected. | Derive the value in the resolver, or restructure the condition. |
| `this token is not supported in a template expression` | A token in the wrong place, such as `)` or `.` where a value was expected. | Check the expression for a missing operand. |
| `empty expression` | `{}` or `{ }` in the template. | Remove it or fill it in. |
| `unexpected token in expression` | Two values side by side, such as `{a b}`. | Add an operator or split into two interpolations. |
| `` expected `)` `` | An unclosed parenthesis. | Close it. |
| `` expected a field name after `.` `` | `data.` or `data.1`. | Field names must be identifiers. |
| `` invalid number `X` `` | A number with two dots, such as `1.2.3`. | Fix the literal. |
| `unterminated string` | A string literal without its closing quote. | Close the quote. |
| `bad escape` | A backslash at the very end of a string. | Remove the backslash or escape it. |

## Markup and blocks

| Message | Cause | Fix |
|---|---|---|
| `` unexpected closing tag `</X>` `` | A closing tag at the top level with no matching opener. | Remove it or add the opening tag. |
| `` `</X>` does not match `<Y>` `` | Elements are closed in the wrong order. | Close the inner element first. |
| `` `<X>` is not closed `` | The file ends, or a block ends, before `</X>`. | Add the closing tag. Void elements such as `<input>` and `<br>` need none. |
| `` unterminated `<X>` `` | The file ends inside a start tag. | Finish the tag with `>`. |
| `unterminated closing tag` | `</div` with no `>`. | Add `>`. |
| `unterminated comment` | `<!--` with no `-->`. | Close the comment. |
| `expected an attribute name` | A stray character, such as `=`, where an attribute should start. | Remove it. |
| `unterminated attribute value` | A quoted attribute value with no closing quote. | Close the quote. |
| `` unclosed `{` in attribute `` | `class="a {x"`. | Close the brace. |
| `` unclosed `{` `` | A `{` in text or an attribute with no matching `}`. An unclosed string inside braces also ends up here, because the scanner skips strings. | Close it. To show a literal brace, use `&#123;`. |
| `` unknown block `{…}` `` | A tag starting with `#`, `/`, `:` or `@` that is not `#if`, `#each`, `:else`, `/if` or `/each`. `{#await}` does not exist; `{@html}` is the only `@` block. | Use one of the supported blocks. |
| `` `{#if}` is not closed with `{/if}` `` | Missing `{/if}`, a `{/each}` in its place, or a second `{:else}` after the final `{:else}`. | Close the block correctly. |
| `` expected `{:else}` or `{:else if …}` `` | Anything else after `:else`, such as `{:else unless x}`. | Use `{:else}` or `{:else if cond}`. |
| `` `{:else}` outside `{#if}` `` | `{:else}` with no open `{#if}`. | Move it inside the `{#if}`. |
| `` `{/if}` without `{#if}` `` / `` `{/each}` without `{#each}` `` | A closing block with nothing to close. | Remove it. |
| `` expected `{#each list as item}` `` | The `as` keyword is missing. | Write `{#each data.items as item}`. |
| `invalid item name` / `invalid index name` | `{#each list as 1}` or `{#each list as item, 2}`. | Use identifiers: `{#each list as item, i}`. |
| `` `{#each}` is not closed with `{/each}` `` | Missing `{/each}`. | Add it. |
| `` `{#each}` needs a list field, such as `data.items` `` | The list is a literal or an operator expression. | Iterate over a field. |

### Scripts and styles

| Message | Cause | Fix |
|---|---|---|
| `` `<script>` must be at the top level of a page `` (or `<style>`) | A script or style nested inside an element. | Move it to the top level. |
| `a page can have only one script of each kind` | Two `<script>` or two `<script context="module">` blocks. | Merge them. |
| `` unclosed `<script>` `` (or `<style>`) | No closing tag. | Add it. |
| unclosed `{`, unterminated comment, empty selector, or unclosed `:global(` in `<style>` | The style block is not valid enough to scope. | Close the brace, comment, or `:global(…)`. The help line points at `:global` and `<style global>`. |

A page with two `<style>` blocks is not an error: the last one wins. With scoping on, a selector the rewriter cannot handle fails the build. `html`, `body`, and `:root` are left unscoped on purpose.

## Components and data sources

```perk fail title=card.perk
<Card title="Hello" />
```

A tag that starts with an uppercase letter is a component. `<DataSource>` is built in. Any other name comes from an import, `import Header from "$lib/Header.perk"`. See [Components](/docs/pages-and-routes/#components).

| Message | Cause | Fix |
|---|---|---|
| `` unknown component `<X>` `` | A capitalised tag with no matching import. | Add `import X from "$lib/X.perk"`, or use a lowercase tag. |
| `` `<X>` needs a `prop` prop `` | The component template reads `prop` and the tag does not pass it. | Write `prop="…"` or `prop={expr}`. |
| `` `<X>` has no prop `name` `` | The tag sets a name the template does not read. | Remove it, or read `{name}` in the component. |
| `` prop `name` has no fields `` | The component reads `name.field`, and the parent passed a string or an expression that is not a path. | Pass `name={data.author}`, or pass the field itself. |
| `` prop `name` must be a string or one `{expression}` `` | A bare attribute, or text mixed with an expression. | Write `name="…"` or `name={expr}`. |
| `` `<X>` has no element to receive an event `` | An event attribute on a component whose template has no element. | Put an element in the component; the event is placed on its root. |
| `` `<X>` has no `<slot>` for its contents `` | The tag has children and the component has no `<slot />`. | Add a slot, or remove the children. |
| `` a component can have only one `<slot>` `` | Two default slots in one component. | Keep one `<slot />`. Named slots use `<slot name="title" />`, each name once. |
| `` `<slot name="title">` is already in this component `` | The same slot name twice. | Keep one of that name. |
| `` `<X>` has no `<slot name="title">` `` | A child has `slot="title"` and the component has no such slot. | Add the slot, or remove the attribute. |
| a layout's `<slot>` has no name | `<slot name="…">` in a layout. | Layouts take one unnamed `<slot />`. Named slots are for components. |
| `component cycle: …` | A component imports itself, directly or through another file. | Break the cycle. |
| `` `$state` `name` is already declared in `…` `` | The same `$state` name in the page, a layout and a component on one page. | Rename one of them. |
| `` a component cannot set `<title>` `` | A `<title>` in a component file. | Put the title on the page, or on a layout. |
| `` `prerender` belongs on the page, not on a component `` | `export const prerender = true` in a component. | Put it on the page. |
| `` <DataSource> needs `source={…}` `` | `source` is missing. | Add `source={name}`. |
| `` `source` must name an import from "$sources" `` | `source={data.x}` or another non-name expression. | Write `source={account}`: braces and a bare name. |
| `` <DataSource> needs `load="server"` or `load="client"` `` | `load` is missing. | Add it. There is no default. |
| `` `load` must be "server" or "client" `` | Any other value. | Use one of the two. |
| `` unexpected attribute `X` on <DataSource> `` | Anything other than `source={…}`, `load="…"`, `args={{ … }}` and `let:name`. A quoted `source="account"` or a braced `load={x}` also lands here. | Remove it, or fix its form. Pass arguments with `args={{ … }}`. |
| `` `args` takes an object, such as `args={{ page: 1, slug }}` `` | `args="…"` or `args={x}`. | Use double braces: an object literal inside the expression braces. |
| `` `X` is not an argument name `` / `` argument `X` is given twice `` | A key that is not an identifier, starts with `__`, or repeats. | Use each identifier once; `__` keys are reserved. |
| `` `X` is `$state`, and a `load="server"` source is loaded once, before any state changes `` | A server source's `args` reads state. | Use `load="client"`, which loads again when the state changes. |
| `` `X` cannot be a source argument `` | An `args` value reads another source's data or an `{#each}` item. | Pass literals, route parameters or (client only) `$state`. Compute anything else in the resolver. |
| `` `X` is loaded twice on this page with different `args` `` | Two `<DataSource>`s for one source disagree on `args`. | Give them the same `args`, or split the source. |
| `` `X={{ … }}` is an object, and only `<DataSource args>` takes one `` | Double braces on an element or component attribute. | Use a single `{expr}`. |
| `` invalid `let:` name `` | `let:1x` or similar. | Use an identifier. Without `let:`, the binding is `data`. |
| `` `X` is not imported from "$sources" `` | The page uses a source it never imported. | Add `import { X } from "$sources";` to the script. |

```perk fail title=account.perk
<DataSource source={account} load="server" let:data>
  <h1>Hello, {data.displayName}</h1>
</DataSource>
```

## The page script

The script is tokenized as JavaScript, so comments, strings, template literals and regular expressions are skipped, and statements can span lines, share a line, and leave out semicolons. The compiler reads the top-level `import … from "$sources"` statements, the component imports `import Name from "$lib/….perk"` (or a relative path ending in `.perk`), and each `let x = $state(…)`. Everything else is passed to the browser untouched. See [State and events](/docs/state-and-events/).

```perk fail title=nested-state.perk
<script>
  function reset() {
    let count = $state(0);
  }
</script>
<p>Hi</p>
```

`$state` only initialises a top-level `let`. **Fix:** move the declaration out of the function.

| Message | Cause | Fix |
|---|---|---|
| `import sources by name` | A default or `* as` import from `"$sources"`. | Use named imports: `import { account } from "$sources"`. |
| `` `X` is already imported as source `Y` `` | Two `$sources` imports give different sources the same local name. | Rename one with `as`. |
| `` `Name` is already imported `` | One script imports the same component name twice. A layout and a page may both import it. | Import it once in that script. |
| `a component import names one component` | `import { Header } from "$lib/Header.perk"`. | Use a default import: `import Header from "$lib/Header.perk"`. |
| `` `name` cannot be a component tag `` | The component import name does not start with an uppercase letter. | Use `Header`, then write `<Header>`. |
| `` `spec` is not a component path `` | The spec is not `$lib/….perk` or a relative path ending in `.perk`. | Fix the path. `$lib` is `src/lib`, next to `src/routes`. |
| `` cannot read component `spec` `` | The file is not there. | Check the path. |
| `` expected `from "…"` ``, `` expected `,` or `}` in the import list `` | A malformed import. | Fix the import syntax. |
| `` expected `;` or a new line after … `` | Two statements on one line with nothing between them. | Add a `;`. |
| `unterminated string`, `unterminated template literal`, `unterminated comment`, `unterminated regular expression`, `` unclosed `{` `` | The script does not tokenize. The error points at where the construct starts. | Close it. |
| `` `$state(…)` can only initialise a top-level `let` `` | `$state` inside a function or block, or inside a larger expression such as `1 + $state(0)`. | Declare it at the top level. |
| `` `$state` is declared with `let`, not `const` `` | `const x = $state(…)` or `var x = $state(…)`. | Use `let`. |
| `` declare `$state` variables in a `let` of their own `` | `let n = $state(0), m = 2`. | Split the declaration. |
| `` expected `$state(…)` to be the whole initialiser `` | `let n = $state(0) + 1`. | Assign the call alone. |
| `` `$state` `name` is declared twice `` | Two declarations of one name in a script. | Rename one. |
| `` `$state` takes one initial value `` | `$state(1, 2)`. | Pass one value. |
| `initial state cannot be a template literal` | `` $state(`hi`) ``. | Use a quoted string. |
| `initial state must be a literal string, number, boolean, null, array or object` | `$state(other)`: a name or expression. | Use a literal, including `[]` and `{ name: "Ada" }`. |

## Scope and generation

These come from the code generator, which knows where each name comes from and which regions the browser renders.

| Message | Cause | Fix |
|---|---|---|
| `` `X` is not defined here `` | A template name that is not a `$state` variable, a `<DataSource>` binding in scope, or an `{#each}` item or index. Script `const`s and functions are not visible to templates. | Read a field from a source, or declare state. |
| `an object key in `$state` is a name or a string` | A computed key in an object literal. | Write `name: value`. |
| `` a `load="server"` source cannot appear inside a region the browser renders `` | A server source inside `{#if}` or `{#each}` that depends on state, or inside a client source. | Load it with `load="client"`, or move it outside the region. |
| `` `X` comes from a server-rendered `{#each}`, so the browser cannot see it here `` | A state-dependent region inside a server-rendered loop reads the loop item. One block is shared by every row. | See below. A handler can read the row. |

```perk fail title=feed.perk
<script>
  import { activity } from "$sources";
  let open = $state(false);
</script>
<DataSource source={activity} load="server">
  {#each data.items as item}
    {#if open}<p>{item.description}</p>{/if}
  {/each}
</DataSource>
```

The browser rebuilds that region from the handoff payload, which carries source fields but not individual loop items, and one block key is shared by every row. **Fix:** load the source with `load="client"` so the browser renders the loop, or move the region outside the loop. A handler on an element Rust rendered is different: the fields it reads are written on that element as `data-perk-row`, and the click merges them into the handler.

```perk fail title=late.perk
<script>
  import { account } from "$sources";
  let open = $state(false);
</script>
<button onclick={() => open = true}>Open</button>
{#if open}
  <DataSource source={account} load="server">
    <p>{data.displayName}</p>
  </DataSource>
{/if}
```

### Event handler attributes

Any attribute longer than two characters that starts with `on` is an event handler.

| Message | Cause | Fix |
|---|---|---|
| `` `onX` needs a function, for example `onX={() => …}` `` | A quoted or unquoted string value, such as `onclick="save()"`. | Use a braced JavaScript expression. |
| ``event handlers take a single `{…}` value`` | `onclick="a {f}"`, a quoted value with text around the braces. | Use `onclick={f}`. |

## Errors from rustc

The compiler does not see your Rust types, so some mistakes surface when Cargo compiles the generated module. The error points into `perk_generated.rs` in `OUT_DIR`; see [Generated code](/docs/generated-code/) to read it.

| rustc error | Usually means |
|---|---|
| ``no field `display_name` on type …`` | The template reads `data.displayName` and the view has no `display_name` field. Template names are converted from camelCase to snake_case. |
| ``the trait bound `Vec<…>: ToJs` is not satisfied`` | You interpolated a list or struct. Only strings, numbers, booleans and `Option` of those can be shown. See [JS value semantics](/docs/js-value-semantics/). |
| ``the trait bound `…: JsLength` is not satisfied`` | `.length` on something that is not a `String`, `str`, `Vec` or slice, such as an `Option<String>`. |
| ``cannot find function `x` in module `crate::sources` `` | A page imports a source with no resolver of that name. |
| ``… is not a Perk resolver`` | The resolver's signature is neither `async fn(&Ctx) -> Result<View, Error>` nor `async fn(&Ctx, Args)`, or the args type does not derive `Deserialize` or borrows (`&str` instead of `String`). See [Data sources](/docs/data-sources/#the-resolver-signature). |
| ``cannot find type `AppState` in the crate root`` | `build_script()` assumes `crate::AppState` and `crate::sources`. Use [`compile`](/docs/compiler-api/) to choose other paths. |

If the generated code compiles but the browser shows empty text where the server showed a value, the view probably serialises with snake_case names. See [Troubleshooting](/docs/troubleshooting/#text-disappears-after-an-update).
