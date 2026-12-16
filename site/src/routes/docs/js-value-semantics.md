---
title: JS value semantics
description: How the Rust renderer evaluates template expressions with JavaScript's rules, so the server and the browser produce the same text.
section: Reference
order: 604
---

A Perk template expression can run twice: once in Rust, when the server renders the page, and again in JavaScript, when the browser re-renders a [block](/docs/blocks-and-updates/) after state changes. If the two disagreed, a page would change its text the moment the browser took over. The `perk::js` module exists to prevent that. It gives the Rust renderer a small model of JavaScript values and implements the rules the template language needs.

This page describes those rules. The function signatures are in the [Runtime API](/docs/runtime-api/#the-js-module).

## Values

Every expression evaluates to a `Val`:

```rust
pub enum Val<'a> {
    Undefined,
    Null,
    Bool(bool),
    Num(f64),
    Str(Cow<'a, str>),
    List(Vec<Val<'a>>),
    Obj(Vec<(Cow<'a, str>, Val<'a>)>),
}
```

A template can also hold an array or an object when that value comes from `$state`. Comparing two arrays with `===` is false, matching JavaScript. A template can read fields through structs and loop over lists. The text a primitive shows is one of the cases above. An array is joined with commas and an object is `[object Object]`.

### From Rust types

Field reads go through the `ToJs` trait:

| Rust type | `Val` |
|---|---|
| `String`, `str` | `Str`, borrowed, not copied |
| `bool` | `Bool` |
| `i8` to `i64`, `isize`, `u8` to `u64`, `usize` | `Num`, converted with `as f64` |
| `f64`, `f32` | `Num` when finite (an `f32` is widened to `f64`); `NaN` and `±Infinity` are `Null` |
| `Option<T>` | `None` is `Null`; `Some(v)` is `v`'s value |
| `&T`, `Box<T>` | the inner value |
| `Val` | itself |

Anything else, such as a `Vec`, a struct or a `chrono` date, has no `ToJs` implementation, so interpolating it is a rustc error at build time. Format dates and money in the resolver and expose the result as a `String` field.

Floats render as the value the browser will receive. Server data reaches the browser through `serde_json::to_value`, and JSON has no `NaN` or `Infinity`, so a non-finite field becomes `null` in both targets: it renders as empty text, it is falsy, and `=== null` is true. The same function widens an `f32` to `f64`, so both targets render `0.1f32` as `0.10000000149011612`.

> [!TIP]
> Use `f64` for fractional numbers in views if you want `0.1` to read as `0.1`. If a missing or undefined number should say something, decide that in the resolver, for example with an `Option<f64>` and an `{#if}`.

Integers above 2^53 lose precision when converted to `f64`, exactly as they do in the browser's `JSON.parse`. Send large ids as strings.

### Literals

String, number, `true`, `false` and `null` literals map directly. `undefined` is accepted and treated as `null` in both targets, so `x === undefined` compiles to a comparison with `null`. Unary `-` negates a number and unary `+` converts a value to a number.

## Arithmetic and conditional expressions

Rust uses `f64` for arithmetic. A calculation can produce a non-finite number, even though a server field containing one arrives as `null`. Both renderers evaluate the calculation locally.

| Expression | Displayed value |
| --- | --- |
| `2 + 3 * 4` | `14` |
| `"2" + 3` | `23` |
| `"2" * 3` | `6` |
| `-5 % 2` | `-1` |
| `1 / 0` | `Infinity` |
| `0 / 0` | `NaN` |
| `0 ?? 5` | `0` |
| `0 ? 1 : 2` | `2` |

Addition concatenates when either primitive is a string. Arrays and objects first take their string form. In concatenation, `null` and a missing field become the words `null` and `undefined`. Direct interpolation displays both as empty text.

The conditional operator evaluates only the selected branch. Nullish fallback evaluates the right side only when the left side is `null` or `undefined`. For example, `data.author?.name ?? "Guest"` preserves an empty name and uses the fallback for a missing author.

## Truthiness

Conditions in `{#if}` and the operands of `!`, `&&` and `||` use JavaScript's `Boolean(v)`:

| Value | Truthy? |
|---|---|
| `undefined`, `null` | no |
| `false` | no |
| `0`, `-0`, `NaN` | no |
| any other number | yes |
| `""` | no |
| any other string, including `"0"` and `"false"` | yes |

## Logical operators return booleans

This is the one place the template language departs from JavaScript on purpose. `a && b` and `a || b` always produce `true` or `false`, never one of their operands. Rust compiles them to `Val::Bool(a.truthy() && b.truthy())`, and the browser code is `!!(a) && !!(b)`, so the targets still agree.

The consequence is that the common JavaScript fallback idiom shows the word `true`:

```perk title=fallback.perk
<script>
  let name = $state("");
</script>
<p>{name || "Anonymous"}</p>
<p>{#if name}{name}{:else}Anonymous{/if}</p>
```

The first paragraph renders `true`. Use `{#if}` with `{:else}` as in the second, or compute the fallback in the resolver.

## Strict equality

`===` and `!==` follow JavaScript's strict equality. Values of different types are never equal, so `1 === "1"` is false.

| Pair | Equal when |
|---|---|
| `undefined`, `undefined` | always |
| `null`, `null` | always |
| two booleans | same value |
| two numbers | numerically equal; `NaN` equals nothing, and `0 === -0` |
| two strings | same characters |
| anything else | never |

`==` and `!=` are rejected at build time with "loose equality is not supported".

## Relational comparison

`<`, `<=`, `>` and `>=` use JavaScript's abstract relational comparison:

1. If both sides are strings, compare them by UTF-16 code unit, as the browser does. Rust's own string ordering compares UTF-8 bytes, which differs for characters outside the Basic Multilingual Plane, so the renderer re-encodes both sides. `"10" < "9"` is true, because `"1"` sorts before `"9"`.
2. Otherwise, convert both sides to numbers and compare. If either side is `NaN`, every operator returns false, including `<=` and `>=`.

Number conversion follows `Number(v)` for the cases the language can produce:

| Value | Number |
|---|---|
| `undefined` | `NaN` |
| `null` | `0` |
| `false`, `true` | `0`, `1` |
| `""` or whitespace only | `0` |
| `"Infinity"`, `"+Infinity"`, `"-Infinity"` | the infinity |
| a decimal or exponent string such as `" 12.5 "`, `"1e3"` | its value, ignoring surrounding whitespace |
| anything else | `NaN` |

So `"10" > 9` is true, since the string converts to 10, and `null < 1` is true.

> [!NOTE]
> Hexadecimal, octal and binary strings such as `"0x10"` convert to `NaN` in Rust but to a number in the browser. Comparing such strings against numbers is not consistent between targets yet. Convert them in the resolver.

## .length

A path ending in `.length` reads the length of the value before it:

| Rust type | `.length` |
|---|---|
| `String`, `str` | UTF-16 code units, as in JavaScript. `"héllo"` is 5 and `"😀"` is 2. |
| `Vec<T>`, `[T]` | number of elements |

For `Option<String>`, use `data.name?.length ?? 0` to check for a missing name before reading its length. `.length` is only special as the last segment of a path, as in `data.items.length`.

## Number formatting

Interpolated numbers use JavaScript's `Number.prototype.toString()`:

| Number | Text |
|---|---|
| `1.0` | `1` |
| `-0.0` | `0` |
| `0.1 + 0.2` | `0.30000000000000004` |
| `123456.0` | `123456` |
| `1e21` | `1e+21` |
| `1.5e-7` | `1.5e-7` |
| `f64::NAN`, `f64::INFINITY` fields | empty text, because they reach the browser as `null` |

Between `1e-6` and `1e21` the renderer uses Rust's shortest round-trip formatting, which matches ECMAScript in that range. Outside it, numbers use exponent notation with an explicit `+` on positive exponents. There is no locale formatting such as thousands separators; do that in the resolver.

## Rendering text

An interpolation such as `<p>{data.name}</p>` writes `to_text()` of the value, escaped:

- `null` and `undefined` render as empty text.
- `true` and `false` render as `true` and `false`.
- Numbers render as above.
- The five characters `&`, `<`, `>`, `"` and `'` become `&amp;`, `&lt;`, `&gt;`, `&quot;` and `&#39;`.

`{@html field}` writes a server-loaded value without escaping; see [Raw HTML](/docs/template-syntax/#raw-html-html).

## Rendering attributes

An attribute whose whole value is one expression, such as `disabled={busy}` or `value={data.name}`, follows these rules:

| Value | Output |
|---|---|
| `true` | bare attribute: ` disabled` |
| `false`, `null`, `undefined` | attribute omitted |
| anything else | ` name="…"` with the text escaped as above |

An attribute that mixes text and expressions, such as `class="card {kind}"`, always writes the attribute and renders each expression as text, so `false` there becomes the word `false` and `null` becomes nothing.

Static attribute values are written as you typed them, entities included, with any `"` replaced by `&quot;`.

## The browser side

The browser does not reimplement any of this. It evaluates the same expressions natively, and the runtime's helpers mirror the Rust output:

| Rust | Browser runtime |
|---|---|
| `js::text` | `esc(v)`: `null` and `undefined` become `""`, otherwise `String(v)`, with the same five replacements |
| `js::attr` | `attr(name, v)`: same rules for `true`, `false`, `null` and `undefined` |
| a field path `data.a.b` | `data?.a?.b`, so a missing value is `undefined` and renders as empty text |

The last row explains a common symptom. In Rust, a field the view does not have is a compile error. In the browser, a field the JSON does not have is silently `undefined`. If a block shows text from the server and goes blank after an update, serde probably writes the field under a name that is neither the template's nor its snake_case form, such as a `#[serde(rename)]`. See [Troubleshooting](/docs/troubleshooting/#text-disappears-after-an-update).

## Safe JSON in the page

When the browser needs server data to rebuild a block, the server embeds it in a `<script type="application/json">` element (the [handoff payload](/docs/handoff-payload/)). `html_safe_json` writes `<`, `>` and `&` as `<`, `>` and `&`, and escapes U+2028 and U+2029, so no string value can close the element or be read as markup.
