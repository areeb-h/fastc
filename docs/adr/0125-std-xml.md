# ADR 0125: std.xml — typed decoding, paths and element views

- **Status:** Proposed 2026-12-20. Nothing here is implemented; the
  examples are the intended surface and have not been compiled.
- **Date:** 2026-12-20
- **Builds on:** ADR 0060 (views and the `json(...)` clause), ADR 0077
  (direct typed JSON decoding), ADR 0110 (arrays), ADR 0117 (std.par, for
  later parallel scans)

## Context

Fastc has `std.json` and no XML support. XML is still what many feeds,
office formats, SOAP and banking interfaces, sitemaps, SVG and
configuration files are written in, and a program that needs it today has
to call C through `extern` or parse text by hand.

Three sketches were considered with the owner (2026-12-20):

1. A tree of `Node = Element(name, attrs, children) | Text(value)` walked
   with `match` and recursion, as most XML libraries offer. Rejected: the
   walking code is long and noisy, it is the part users found ugly, and
   every node is an allocation.
2. Wrapper types for the mapping (`currency: Attr[str]`,
   `amount: Text[float]`). Rejected: the record no longer reads as data.
3. New field syntax (`@id: int`, `tags: [str] at "tag"`). Rejected for
   now: it is a language change for one module, and Fastc already has a
   place for per-format shape: the `json(...)` clause after a type.

The decision takes the remaining direction: the record is the schema
(as with `json.decode`), an `xml(...)` clause says how its fields map,
and documents without a fixed shape are read with **paths** and
**element views**, never by walking nodes.

## Decision

### 1. Typed decoding and encoding

```fastc
import std.xml

type Book(id: int, title: str, tags: [str], note: str? = none) xml(attrs: [id], each: [tags: "tag"])

fn main() fails xml.XmlError {
    book: Book = xml.decode(text)?
    print(book.title, book.tags.count())
    print(xml.encode(book))
}
```

for

```xml
<book id="7"><title>Dune</title><tag>sf</tag><tag>classic</tag></book>
```

- `xml.decode[T: Decode](text: str) -> T fails XmlError` and
  `xml.encode[T: Encode](value: T) -> str fails XmlError`, like
  `json.decode` and `json.encode`. The root element's name is the type's
  name with ADR 0060's `case:` applied (`Book` → `book` by default), or
  `xml(root: "catalog-entry")`.
- **Mapping, by default:** a field is a child element of the same name
  holding its value as text. `int`, `float`, `bool`, `str`, the exact-width
  integers, std.uuid's `Uuid` (canonical text), enums (sum types without fields, by variant name),
  records (nested elements), optionals (absent element: `none`; defaults as
  in JSON) and arrays.
- **The `xml(...)` clause**, beside `json(...)` and using its names:
  - `attrs: [id, lang]`: these fields are attributes of the element.
  - `each: [tags: "tag"]`: an array field is the repeated child `<tag>`,
    with no wrapper element. Without `each`, an array is a wrapper element
    of the field's name around one child per item, named `item` or
    `each: [tags: "tags/tag"]`.
  - `text: amount`: this field is the element's own text
    (`<price currency="EUR">12.50</price>` is
    `Price(currency: str, amount: float) xml(attrs: [currency], text: amount)`).
  - `case:`, `rename:`, `skip:`, `omit_none`, `deny_unknown` mean what they
    mean in `json(...)`. Without `deny_unknown`, unknown elements and
    attributes are skipped.
  - `ns: "urn:example:books"` and `prefix: "b"` for namespaced documents
    (section 5).
- The checker refuses a clause naming a missing field, an attribute or
  text field that isn't a scalar, two fields mapped to one name, more than
  one `text:` field, and `text:` beside element fields (mixed content is
  read with paths, section 2). Each refusal gets an error golden.
- Decoding goes straight from the text into the record, as ADR 0077 does
  for JSON, with no tree in between. `check:` invariants (ADR 0062) run as
  they do for JSON.

### 2. Documents without a fixed shape: paths

```fastc
doc = xml.parse(text)?

title = doc.text("catalog/book/title")?
ids = doc.ints("catalog/book/@id")?
tags = doc.texts("//tag")
first_sf = doc.text("catalog/book[tag = 'sf']/title") catch "none"
count = doc.count("catalog/book")
```

- `xml.parse(text: str) -> Doc fails XmlError` reads and checks the whole
  document once.
- A `Doc` (and an `Element`, section 3) answers paths:
  - `text(path) -> str fails XmlError`, `int`, `float`, `bool`: the first
    match's text, converted; missing or not convertible is an `XmlError`
    naming the path. An optional value is the usual
    `doc.text("a/b") catch ""`; no separate `maybe_` functions.
  - `texts(path) -> [str]`, and `ints`, `floats` (these fail if a match
    doesn't convert): every match, in document order.
  - `all(path) -> [Element]`, `first(path) -> Element?`, `count(path) -> int`,
    `has(path) -> bool`.
  - `decode[T](path) -> T fails XmlError`: the first match read as a typed
    record (section 1).
- **Path grammar**, a small XPath subset chosen to be checked when it is a
  literal (a bad literal path is a compile error with a span; a path built
  at run time is checked when used):
  - steps separated by `/`, relative to the document or element;
    `//` for any depth; `*` for any element; `..` is not supported;
  - `@name` as the last step: an attribute;
  - `text()` is implied by the typed getters and not written;
  - predicates: `[n]` (1-based position, as in XPath),
    `[@name = 'v']`, `[child = 'v']`, `[@name]` (present); comparisons
    `=`, `!=`, `<`, `<=`, `>`, `>=` on numbers when both sides convert;
    no functions, axes or unions.
- A path is matched over the parsed document's index (section 6) without
  allocating per node; `texts` and `all` allocate their result arrays only.

### 3. Element views

```fastc
for book in doc.all("catalog/book") {
    print(book.attr("id")?, book.text("title")?, book.texts("tag").count())
}

cheap = doc.all("//book")
    .filter(b => (b.float("price") catch 0.0) < 10.0)
    .map(b => b.text("title") catch "")
```

- An `Element` is a view into its `Doc`: a reference to the document and
  the element's position. It holds the document alive (counted like any
  other value), costs no copy, and answers the same path functions
  relative to itself, plus:
  - `name() -> str`, `attr(name) -> str fails XmlError`, `attrs() -> {str: str}`;
  - `own_text() -> str` (its direct text, for mixed content) and
    `all_text() -> str` (every text below it, in order);
  - `children() -> [Element]` for the rare loop over unknown children.
- Because `all` returns an ordinary array, the array pipeline
  (`filter`, `map`, `reduce`, fused loops of ADR 0067 RI1) applies with no
  XML-specific API.
- There is no `Node` sum type in the public API and no indexing syntax on
  elements (Fastc has no user-defined indexing; `attr("id")` is a call).

### 4. Large files: streaming

```fastc
mut total = 0
for item in xml.each(text, "catalog/book") {
    b: Book = item.decode()?
    total += b.tags.count()
}
```

- `xml.each(text, path) -> [Element]` in the first slice indexes only the
  matching subtrees; a later slice may read from a file or socket without
  holding the whole text (`xml.each_file(path, …)`), once std.fs offers
  streaming reads. Planned, not part of the first slice.

### 5. Namespaces, encoding, errors

- **Namespaces:** off unless asked for. `xml.parse_ns(text, prefixes: {"b": "urn:example:books"})`
  resolves prefixes to URIs, and paths then name elements as `b:title`
  meaning the URI, whatever prefix the document used. The typed clause
  takes `ns:` and `prefix:`.
- **Text encoding:** UTF-8 input only in the first slice; a declaration of
  another encoding is an `XmlError` ("convert to UTF-8 first"). Character
  references (`&#233;`, `&#xE9;`) and the five predefined entities are
  decoded; CDATA is text.
- **Output:** `encode` writes UTF-8 with `<?xml version="1.0" encoding="UTF-8"?>`
  (or none, with `xml.encode_fragment`), escapes `<`, `&`, `>` in text and
  `"` in attributes. A record holding a `Secret` isn't `Encode`, so
  encoding it is refused when compiling, as for JSON.
- **Errors:** `export type XmlError(line: int, column: int, message: str, path: str = "")`.
  `path` names where a typed decode or a path getter failed
  (`catalog/book[2]/price`). Messages follow the JSON ones (same wording
  for missing fields, wrong types, `check:` refusals).

### 6. Safety and limits (untrusted input by default)

- **No DTDs and no external entities.** A `<!DOCTYPE` with an internal
  subset, any `<!ENTITY`, or an external identifier is an `XmlError`. This
  rules out external-entity reads (XXE) and entity expansion ("billion
  laughs") by construction instead of by limits.
- **Limits**, with defaults and an `xml.Limits` record taken by
  `parse_with` and `decode_with`: depth 256, attributes per element 1024,
  name length 1024, total size 64 MiB, nodes 16 million. Exceeding one is
  an `XmlError` naming it.
- Well-formedness is checked fully: matching tags, one root, unique
  attribute names, legal name and text characters, no `<` in attribute
  values, no `--` in comments.
- The parser is written in Fastc where speed allows and in runtime C
  otherwise; any C part falls under security-guidelines section 8 and gets
  a security review, fuzzing (`cargo fuzz` or AFL over the C entry points,
  and a differential test against libxml2 in non-validating mode on the
  W3C XML conformance suite), bounds checks on every read and checked
  arithmetic on offsets.

### 7. Representation and speed

- `parse` makes two allocations: a copy of the text (or a reference, when
  the caller's string is kept alive) and one array of 16-byte entries
  (kind, name offset and length, first attribute, first child, next
  sibling, text range). Names and texts are slices of the text; text that
  needs unescaping is decoded into a side buffer only when it is read.
- Paths compile once (literal paths at compile time) into a small step
  program run over the entries; `count` and `has` allocate nothing.
- Typed `decode` reads straight from the text like ADR 0077, with field
  dispatch by name length and bytes, and reuses whatever the JSON
  performance work (2026-12-20 research) proves: SIMD scanning for `<`,
  `&` and quotes, string views into the input, bump allocation.
- Targets, to be measured before any claim: decode within 1.2× of
  pugixml's DOM parse on the same input, and fewer allocations than
  libxml2's reader; numbers go into `docs/performance/` with the method.

## Alternatives considered

- **A `Node` tree as the main API** (sketch 1): familiar from other
  languages, rejected for the walking code it forces and its allocations.
  `children()` remains for the rare case.
- **Wrapper types** (sketch 2) and **new field syntax** (sketch 3):
  rejected above. If the clause proves awkward in use, field syntax can be
  proposed later as its own ADR.
- **Full XPath 1.0:** functions, axes and unions make paths a second
  language to learn and to secure; the subset covers the cases seen in
  feeds and configuration files. It can grow.
- **Binding libxml2 through `extern`:** fast to ship, but brings a large C
  attack surface, a different error model and global state, and still
  needs the typed mapping.
- **Validation against XSD or DTD:** out of scope; typed decoding with
  `deny_unknown` and `check:` covers what applications check.

## Consequences

- One more std module with a typed clause, so the checker, `fastc docs`,
  `fastc symbols`, the editor grammar (the `xml(...)` clause), the agent
  guide and recipes all change in the slice that ships it, per the
  language change contract.
- `xml(...)` beside `json(...)` on one type is allowed; each format reads
  its own clause.
- New `Decode` and `Encode` support for XML follows the JSON shapes
  machinery, so the compiler's generated readers grow; their size is
  measured per slice.

## Slices

1. **X1, parse and paths:** `parse`, `Doc`, `Element`, the path getters,
   limits, errors; goldens for every getter and refusal; fuzzing and the
   conformance comparison; security review.
2. **X2, typed decode and encode:** the `xml(...)` clause, the checker's
   refusals, direct decoding, `encode`; round-trip goldens; error goldens
   for each clause refusal; recipe `xml_feed`.
3. **X3, namespaces and `each`:** `parse_ns`, namespaced clauses, the
   subtree index for `each`.
4. **X4, speed:** the measurements of section 7, against pugixml,
   libxml2 and Rust's quick-xml on the same files.

## Open questions

1. The array default without `each:` (a wrapper element with `item`
   children) versus requiring `each:` for every array.
2. Whether `text()` and `int()` on a path that matches several elements
   should fail rather than take the first.
3. Whether `Element` views should keep the whole document alive (simple,
   proposed) or be valid only inside a `region` (cheaper, ADR 0066 O5).
