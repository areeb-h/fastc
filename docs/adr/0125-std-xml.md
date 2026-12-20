# ADR 0125: std.xml — typed decoding, paths and element views

- **Status:** Proposed 2026-12-20, with *Revisions 1 to 5* (four outside
  reviews and a readability pass, same day) replacing the sections they name. Nothing here is implemented;
  the examples are the intended surface and have not been compiled.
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

## Revision 1 (2026-12-20, after an outside review)

An outside review of this ADR found that some of its rules would be wrong
for financial messages, the main use B9 has for it. Where this revision
and the sections above disagree, this revision holds.

### R1. A scalar getter takes exactly one match

Taking the first of several matches hides a malformed or tampered
message: a payment with two amounts must not quietly use the first.

| Call | No match | One match | Several matches |
| --- | --- | --- | --- |
| `text(path)`, `int`, `float`, `bool`, `decimal[P, S]`, `decode[T]` | `XmlError` | the value | `XmlError` naming the path and the count |
| `maybe_text(path)`, `maybe_int`, … `maybe_decode[T]` | `none` | the value | `XmlError` |
| `first(path) -> Element?` | `none` | the element | the first, in document order |
| `all(path) -> [Element]`, `texts`, `ints`, … | `[]` | one item | every match |

- A value that doesn't convert is always an `XmlError`, never `none`, so
  a missing value and an invalid one stay different. This settles open
  question 2 and replaces section 2's "no separate `maybe_` functions".
- The guide and recipes don't use `catch ""` or `catch 0.0` for missing
  data. Section 3's pipeline example becomes:

```fastc
cheap = doc.all("//book")
    .filter(b => b.decimal[10, 2]("price")? < 10.00)
    .map(b => b.text("title")?)
```

- A literal path is checked for syntax when compiling. Whether it
  matches anything, and how often, is known only at run time, and only
  these rules check it.

### R2. Namespaces are resolved in every document

A name is its namespace URI and local name, never the prefix the
document happens to use. ISO 20022 tells message versions apart this way.
This moves into X1, and section 5's "off unless asked for" is withdrawn.

- `xml.parse` resolves every prefix, including the default `xmlns`, and
  checks the declarations: a prefix that isn't bound, or is bound twice
  on one element, is an `XmlError`.
- An unprefixed step in a path matches only elements in no namespace,
  as in XPath. Documents with namespaces pass the prefixes the paths use:

```fastc
doc = xml.parse(text)?
ns = {"p": "urn:iso:std:iso:20022:tech:xsd:pacs.008.001.08"}
amount = doc.decimal[18, 2]("p:Document/p:FIToFICstmrCdtTrf/p:CdtTrfTxInf/p:IntrBkSttlmAmt", ns: ns)?
```

- `xml(ns: "urn:…")` on a type requires the root element and every mapped
  child in that namespace, unless a field says otherwise
  (`ns_of: [field: "urn:…"]`). A root in another namespace is an
  `XmlError` naming both URIs, so a message of the wrong version fails
  before any field is read.
- Attributes without a prefix are in no namespace (XML Namespaces 1.0);
  prefixed attributes are matched by URI like elements.
- `parse_ns` is dropped: `parse` always does this.

### R3. Decimals in XML

`decimal[P, S]` (ADR 0086) is in section 1's list of mapped types, as a
field, an attribute or `text:`. It is read from the text exactly, with
ADR 0086's checks (too many digits fails, naming the path), and never
through `float`:

```fastc
type SettlementAmount(currency: str, amount: decimal[18, 2])
    xml(root: "IntrBkSttlmAmt", attrs: [currency], rename: [currency: "Ccy"], text: amount)
```

A `float` field is still allowed for non-financial documents.

### R4. `each` is selective, and streaming is its own slice

Section 4's `xml.each(text, path)` takes the whole text, so it isn't
streaming. It is renamed `xml.select(text, path)`, which indexes only the
matching subtrees. True streaming is `xml.reader`, which reads a file or
socket in a fixed buffer and yields one matching subtree at a time:

```fastc
for item in xml.read_file("settlement.xml", "p:Document/p:BkToCstmrStmt/p:Stmt/p:Ntry", ns: ns) {
    entry: Entry = item.decode()?
    batch.push(entry)
}
```

- A read or well-formedness error found while the loop runs is returned
  by the next `item.decode()` (or `item.text`, …), with its position.

- Memory is bounded by the buffer plus the largest matching subtree,
  checked against the limits (R6).
- It keeps well-formedness checks, namespace scope and document order
  across buffers. Errors carry a line, a column and a byte offset.
- Leaving the loop early, or cancellation, closes the file. Records seen
  before an error have already been yielded, so code that must not commit
  a partial file collects into a transaction and commits after the loop.
- It needs std.fs to read in pieces. It moves ahead of the speed slice
  (slices below).

### R5. Text handling, stated

- Line ends are normalized as XML 1.0 section 2.11 requires (`\r\n` and
  `\r` become `\n`), and attribute values as section 3.3.3 requires
  for CDATA-typed attributes (each whitespace character becomes a space;
  with no DTD, every attribute is CDATA-typed).
- Character references must name legal XML characters; `&#0;` and lone
  surrogates are errors.
- XML 1.0 only. A `version="1.1"` declaration is an `XmlError` in the
  first slices.
- UTF-8 only at first, documented as a subset, not as a conforming XML
  processor. UTF-16 and legacy single-byte encodings come through a
  separate `std.encoding` (proposed in B9), which CSV and fixed-width
  files need too. EBCDIC stays a package.

### R6. Limits that bound memory and work

Section 6's limits bound the input, not the memory, and its node limit
alone allowed 256 MiB of index. The limits become:

| Limit | Default |
| --- | --- |
| Input size | 64 MiB |
| Index and side-buffer memory, total | 64 MiB |
| Nodes | 4 million (64 MiB of entries at 16 bytes) |
| Depth | 256 |
| Attributes per element | 1024 |
| Name length | 1024 |
| One text or attribute value | 16 MiB |
| Results of one `all` or `texts` call | 1 million |
| Path length and predicates | 1024 bytes, 16 predicates |
| Decoded output of one `decode` | 4 × the input matched |

- Path evaluation does at most nodes × steps work, so no path can run
  longer than a linear pass per step. Predicates don't nest.
- Every limit is in `xml.Limits` and refusing is an `XmlError` naming the
  limit and its value.
- Messages show the path, line and column, and at most 40 bytes of the
  offending text. A field mapped to `Secret` shows none of its value.

### R7. The 16-byte entry, shown

The entry is a target, so here is the layout X1 must meet or revise in
this ADR: start offset of the element's start tag (u32), end offset of its
end tag (u32), first child (u32) and next sibling (u32). The kind,
name, attributes and text are re-read from the input at the start offset
when asked, which is cheap because the tag was already checked. 32-bit
offsets suffice under the 64 MiB input limit. If measurement shows that
re-reading costs too much, the entry grows and this revision changes.

### R8. Views can keep a document alive

An `Element` keeps its whole `Doc` alive, as proposed. `el.detach()`
copies its subtree into a document of its own, for code that keeps a few
small elements from a large file. Views valid only inside a `region`
remain an open question for later (open question 3).

### R9. Benchmarks per workload

Section 7's targets are measured separately for: well-formedness checks
alone, indexing (`parse`), typed decoding, selecting a few fields,
streaming aggregation, and encoding, each with peak memory. Typed
decoding is compared with libraries' own typed decoding where they have
one (quick-xml with serde), not with a DOM parse, which does different
work.

### Slices, revised

1. **X1:** `parse` with namespaces, R1 getters, paths, limits (R6),
   text rules (R5), errors; fuzzing and the conformance comparison;
   security review.
2. **X2:** typed decode and encode, including decimals (R3) and
   namespaced types.
3. **X3:** `xml.read_file` streaming (R4), once std.fs reads in pieces;
   `xml.select`.
4. **X4:** speed (R9).

## Revision 2 (2026-12-20, after a second outside review)

Where this revision and earlier text disagree, this revision holds.

### R10. The reader reports the end of the document

R4 returned a reading error through the next `item.decode()`. A document
whose last matching entry is fine but whose closing tag is broken would
then look valid, since no next item comes. Well-formedness belongs to the
whole document, so the reader reports it, and decoding reports only
decoding:

```fastc
reader = xml.read_file("settlement.xml", "p:Document/p:BkToCstmrStmt/p:Stmt/p:Ntry", ns: ns)?
for item in reader {
    entry: Entry = item.decode()?       # decoding errors only
    process(entry)?
}
reader.finish()?                        # Malformed, IoFailure, LimitExceeded, or the end reached cleanly
```

- A reading or well-formedness error ends the loop: no more items are
  yielded, and `finish()` returns the error.
- `finish()` reads to the end of the document and checks it, even after
  the last match.
- **The checker requires `finish()`.** On every path where the loop ends
  by running out of items, `reader.finish()` must be called before the
  reader goes out of scope. Otherwise the program doesn't compile, and
  the error points at the loop. This uses the same path analysis as the
  `std.memory` leak checks (O6). Leaving by `?`, `return`, `break` or a
  panic closes the file without checking the rest: the function is
  already failing or stopped early on purpose. `reader.close()` says so
  explicitly.
- `xml.select` (in memory) needs no `finish`, because `parse` has already
  checked the whole document.

### R11. Typed errors

```fastc
export type XmlErrorKind = Malformed | Missing | MultipleMatches | InvalidValue
    | NamespaceMismatch | UnknownField | UnsupportedEncoding | LimitExceeded | IoFailure

export type XmlError(kind: XmlErrorKind, line: int, column: int, offset: int, path: str, message: str)
```

Programs `match` on `kind`; `message` is for people and may change
between releases. `LimitExceeded` names the limit in `message`, and
`xml.Limits` field names are stable. This replaces section 5's
`XmlError`.

### R12. Exact comparisons in paths

In a predicate, `[Amount > 10000.50]` compares numbers as exact decimals:
both sides are parsed as decimal text (sign, digits, optional point, no
exponent, at most 76 digits) and compared by value, never through
`float`. If either side isn't such a number, the predicate is false for
that node. In a typed getter it is an `InvalidValue` error when the
literal side isn't a number, found when compiling for a literal path.
`=` and `!=` between two non-numbers compare text exactly, after R5's
normalization.

### R13. Values in paths are parameters, never text

Building a path from input would let input change the query:

```fastc
doc.text("p:Pmt[@id = '{user_input}']/p:Amt", ns: ns)?   # refused when compiling
```

- A path argument must be a string literal or a `const`. An
  interpolated or computed string is refused, with help pointing to
  parameters.
- Values go in as parameters, which are always data:

```fastc
amount = doc.decimal[18, 2]("p:Pmt[@id = $id]/p:Amt", ns: ns, params: {"id": payment_id})?
```

- `$name` is allowed only on the right of a predicate comparison. A
  parameter named in the path but missing from `params`, or given but
  unused, is an error (when compiling where `params` is a literal map).
- Programs that really build paths at run time (a query tool) call
  `xml.path(text) -> Path fails XmlError` explicitly. It checks the same
  grammar and limits, and its result is passed where a literal would go.
  The guide shows it only for that case.

### R14. How many times a field may appear, in typed decoding

R1's exactly-one rule applies to typed decoding too:

| In the document | Field | Result |
| --- | --- | --- |
| Element appears twice | scalar or record | `MultipleMatches` |
| Attribute appears twice | any | `Malformed` (XML forbids it) |
| Missing | required | `Missing` |
| Missing | optional or with a default | `none` or the default |
| Present but empty (`<Amt/>`, `<Amt></Amt>`) | number, decimal, bool, enum, UUID | `InvalidValue` |
| Present but empty | `str` | `""` |
| Repeated | array, `each:` | every occurrence, in order |
| Unknown element or attribute | | skipped, or `UnknownField` with `deny_unknown` |
| Required mapped name in another namespace | | `NamespaceMismatch` |
| More digits than `decimal[P, S]` allows | | `InvalidValue`, naming `P` and `S` |
| Child elements inside a scalar field, or text beside a record's children | | `InvalidValue` (mixed content isn't mapped) |

Leading and trailing whitespace is trimmed for number, decimal, bool,
enum and UUID fields, and kept for `str`.

### R15. Two limit profiles

R6's limits are for `parse` and `decode`, which hold the whole document.
`xml.read_file` and readers over sockets take `xml.StreamLimits`:

| Limit | `Limits` (in memory) | `StreamLimits` |
| --- | --- | --- |
| Total input | 64 MiB | none by default; set it to bound a run |
| Live buffer | the input | 8 MiB |
| Indexed nodes | 4 million, whole document | 1 million, one matching subtree |
| Largest matching subtree | the input | 16 MiB |
| Depth, attributes, names, one text | as R6 | as R6 |
| Total work | nodes × path steps | per subtree, nodes × path steps |

Both budgets count everything the parser holds: the index, namespace
tables, parser state, unescaped and normalized text, and result arrays.
Exceeding either is `LimitExceeded`.

### R16. Parallel decoding (later)

A reader finds subtree boundaries in one pass, so decoding could be
spread over std.par workers, with results and the first error kept in
document order. That needs std.par workers that take counted values
(ADR 0117 P2 or later), so it is listed for X8, not designed here.

### Slices, revised again

| Slice | Scope |
| --- | --- |
| X1 | Parser, namespaces, limits (R6, R15), typed errors (R11), text rules (R5); fuzzing; security review |
| X2 | Typed decoding and encoding, with R14's table as goldens, and decimals |
| X3 | Paths: getters (R1), exact comparisons (R12), parameters (R13), `xml.select` |
| X4 | Streaming readers (R4, R10) with `finish` checked by the checker, cancellation, end-of-document errors |
| X5 | Conformance (W3C suite) and speed (R9) |
| X6 | UTF-16 and legacy encodings through `std.encoding` |
| X7 | XSD tooling: generating record types from a schema (`fastc xml types schema.xsd`), research first |
| X8 | Parallel decoding (R16) and further speed work |

Full XPath, XSLT, editing documents in place and DTD processing stay out.

## Revision 3 (2026-12-20, after a third outside review)

### R17. Streamed items don't outlive their iteration

A reader reuses its buffer, so an item is a view valid only during its
own pass through the loop body. The checker refuses storing one, pushing
it, returning it, capturing it in a function value or keeping it past the
iteration, using the escape rules of `region` blocks (O5). Keeping it
needs `item.detach()`, which copies the subtree, or decoding it into a
record:

```fastc
mut kept = []
for item in reader {
    kept.push(item)              # refused: `item` is valid only in this iteration
    kept.push(item.detach())     # a copy of its own
}
reader.finish()?
```

### R18. `finish()` checks the document; it doesn't make processing atomic

`finish()` proves the whole document was well-formed. It doesn't undo
effects the loop already had. Work that must not happen for a bad file
goes in a transaction that ends after `finish()`, which the guide's
recipe shows:

```fastc
transaction db as tx {
    reader = xml.read_file(path, query, ns: ns)?
    for item in reader {
        entry: Entry = item.decode()?
        insert_entry(tx, entry)?
    }
    reader.finish()?
}
```

For files too large for one transaction, the recipe stages rows into a
table marked by import, then publishes the import in one short
transaction after `finish()`.

### R19. Namespaces survive detaching; attributes compare by expanded name

- `detach()` copies the namespace bindings in scope at the element,
  including inherited ones, onto the copy's root. A re-read of a tag in
  a detached or selected subtree resolves prefixes from those bindings.
- Two attributes with the same namespace URI and local name are
  `Malformed`, whatever their prefixes (XML Namespaces 1.0, section 6.3).
- Both are X1 acceptance tests.

### R20. Path work is budgeted and tested against adversarial input

- Each evaluation counts the nodes it visits, predicates included.
  Past `Limits.path_work` (default: 4 × nodes in the document) it fails
  with `LimitExceeded`.
- `//` visits each node once and yields it once, even when several
  steps could reach it.
- Predicates test one node's attributes or direct children only, so one
  predicate costs at most that node's attributes plus children.
- X3's acceptance includes adversarial documents (deep nesting, wide
  siblings, many attributes) whose evaluation time is linear in their
  size.

### R21. Numeric predicates are strict

R12's "the predicate is false for that node" is withdrawn. Comparing a
node that isn't a decimal number with a number is `InvalidValue`, naming
the path and the node, so a payment with a malformed amount can't drop
out of `//Payment[Amount > 10000.50]` unnoticed. A query that should
skip such nodes says so by filtering first, with a typed getter in
`filter`.

## Revision 4 (2026-12-20, readability: the SQL patterns)

Fastc's `sql` support already solved the same problems: reading one, an
optional or every result typed by where it goes, binding values with
`$name`, and a `for` whose `?` covers every step. std.xml uses those
patterns instead of its own. Where this revision and earlier text
disagree, this revision holds. ADR 0126's `xml { … }` block may replace
any `xml(…)` clause below.

### R22. `one`, `maybe` and `all`, typed by where the result goes

R1's getters per type (`text`, `int`, `decimal[P, S]`, `maybe_text`,
`texts`, …) are replaced by three, as std.sqlite's `one`, `maybe` and
`all`:

```fastc
amount: decimal[18, 2] = doc.one("Document/FIToFICstmrCdtTrf/CdtTrfTxInf/IntrBkSttlmAmt")?
note: str? = doc.maybe("Document/FIToFICstmrCdtTrf/CdtTrfTxInf/RmtInf/Ustrd")?
ids: [int] = doc.all("catalog/book/@id")?
books: [Book] = doc.all("catalog/book")?          # each match decoded as a record
first_book: Element? = doc.first("catalog/book")
```

- `one[T](path) -> T fails XmlError`: exactly one match (`Missing`,
  `MultipleMatches`). `maybe[T](path) -> T? fails XmlError`: none or one.
  `all[T](path) -> [T] fails XmlError`: every match, in document order.
  `first(path) -> Element?` and `count(path) -> int` stay.
- `T` comes from where the result goes, or is written
  (`doc.one[int]("…")`). It is any type `decode` takes, or `Element` for
  a view, or `str` for the text.
- A value that doesn't convert is `InvalidValue`, never `none`.

### R23. `$name` binds values, as in `sql` blocks

R13's `params:` map is replaced by `sql`'s binding:

```fastc
amount: decimal[18, 2] = doc.one("Pmt[@id = $payment_id]/Amt")?
```

- `$name`, `$a.field` and `$(expression)` bind values, each evaluated
  once where the call is written, and are always data. They may appear
  only on the right of a predicate comparison.
- The path is still a literal or a `const` (R13); the checker resolves
  each `$` name in the caller's scope, as `sql` blocks do, and refuses
  an unknown name, a record, an array or a `Secret`.

### R24. Namespaces named once

```fastc
const pacs = xml.ns("urn:iso:std:iso:20022:tech:xsd:pacs.008.001.08")
const head = xml.ns("urn:iso:std:iso:20022:tech:xsd:head.001.001.02", prefix: "h")

doc = xml.parse(text, ns: [pacs, head])?
amount: decimal[18, 2] = doc.one("Document/FIToFICstmrCdtTrf/CdtTrfTxInf/IntrBkSttlmAmt")?
sender: str = doc.one("h:AppHdr/h:Fr/h:FIId/h:FinInstnId/h:BICFI")?
```

- `xml.ns(uri)` and `xml.ns(uri, prefix: "p")` make namespace values,
  normally `const`s. `parse` takes them once. Every path on the document
  and its elements uses them.
- An unprefixed step means the namespace without a prefix in that list,
  or no namespace when there is none. A prefixed step means its listed
  namespace. A prefix not in the list is refused when compiling, for a
  literal path.
- Names still match by URI and local name (R2); the document's own
  prefixes don't matter. The per-call `ns:` argument is removed.

### R25. Streaming as `rows`: the loop's `?` covers every step

R10's `reader.finish()` is withdrawn. `xml.read_file` is accepted only as
a `for`'s iterable, like `db.rows`, and its `?` covers opening the file,
every step, and the check that the document ends well-formed after the
last match:

```fastc
for entry in xml.read_file[Entry](path, "Document/BkToCstmrStmt/Stmt/Ntry", ns: [camt])? {
    process(entry)?
}
```

- With a type argument each match is decoded as that record (decoding
  errors come from the same `?`, naming the path). Without one, each
  match is an `Element` view valid in its iteration only (R17).
- When the loop runs out of matches, the reader checks the rest of the
  document. A problem anywhere fails the `for`'s `?` at that point, as a
  failed step of `rows` does.
- `break`, `return`, `?` and a panic leave without checking the rest;
  the file is closed on every way out. R18's transaction recipe still
  decides what an import commits.
- There is nothing to forget, so the must-call analysis R10 needed (gap
  G8) isn't needed here.

### R26. Examples, rewritten

Section 3's pipeline example becomes a loop, so a bad price fails the
function instead of being replaced by a fallback:

```fastc
mut cheap: [str] = []
for b in doc.all[Element]("//book")? {
    if b.one[decimal[10, 2]]("price")? < 10.00 {
        cheap.push(b.one[str]("title")?)
    }
}
```

## Revision 5 (2026-12-20, after a fourth outside review)

### R27. `$` names only in a path written at the call

A `const` path holding `$id`, exported and used elsewhere, would bind
whichever `id` the caller happens to have. So `$` binding (R23) is
allowed only in a string literal written as the call's path. A `const`
or `xml.path(…)` value holding a `$` is refused. Code that reuses a
path with values wraps it in a function whose parameters are the values:

```fastc
fn amount_of(doc: xml.Doc, payment_id: str) -> Amount fails XmlError =
    doc.one("Pmt[@id = $payment_id]/Amt")
```

### R28. Selective reads and validated imports are different loops

R25 let `break` leave a reader without checking the rest of the document,
so a transaction could commit part of a malformed file. There are now
two loops, and the compiler knows both, as it knows `rows`:

```fastc
# validated import: the loop must run out, so the whole document is checked
transaction db as tx {
    for entry in xml.import_file[Entry](path, "Document/BkToCstmrStmt/Stmt/Ntry", ns: [camt])? {
        insert_entry(tx, entry)?
    }
}

# selective read: stopping early is allowed, and the rest is never checked
for item in xml.read_file(path, "//Ntry", ns: [camt])? {
    if item.one[str]("NtryRef")? == wanted { found = item.detach(); break }
}
```

- In an `import_file` loop, `break` and `return` are refused when
  compiling ("an import must read the whole document; use `read_file` to
  stop early"). `?`, `fail` and panics still leave, as failures, which
  roll an enclosing transaction back.
- `read_file` is documented as unvalidated past the point where the loop
  stopped.

### R29. Every query can fail

Evaluating a path can exceed its work budget (R20) or meet an invalid
value (R21). So `first(path) -> Element? fails XmlError`,
`count(path) -> int fails XmlError` and `has(path) -> bool fails
XmlError` are fallible like `one`, `maybe` and `all`.

### R30. Identifiers compare as text, quantities as numbers

R12 compared any two numbers numerically, so `[@id = 00123]` would
match `123`, which is wrong for account references. Instead:

- a quoted literal (`[@id = '00123']`) and a `$` value of type `str`
  compare as text, exactly, after R5's normalization;
- an unquoted number (`[Amount > 10000.50]`) and a `$` value of a number
  or decimal type compare as exact decimals, under R21's strict rule.

### R31. Namespaces: attributes, no-namespace names, and what is checked when

- An unprefixed attribute in a path (`@Ccy`) is in no namespace, even
  when `parse` was given a default namespace. Prefixed attributes
  (`@h:Ccy`) use the listed namespace.
- `xml.no_ns(prefix: "n")` lists a prefix that means "no namespace", for
  documents mixing namespaced and plain elements under a default:
  `doc.one("Document/n:LegacyRef")`.
- A literal path's prefixes are checked when compiling only when the
  `parse` call and the query are in one function and `ns:` is a literal
  list or a `const`. Otherwise an unknown prefix is a `NamespaceMismatch`
  at run time.
- R24's example read the Business Application Header and the Document
  from one `doc`. They are two documents, each with its own root,
  carried together in an envelope that depends on the network. The
  example becomes:

```fastc
head = xml.parse(header_text, ns: [head_ns])?
doc = xml.parse(document_text, ns: [pacs])?
sender: str = head.one("AppHdr/Fr/FIId/FinInstnId/BICFI")?
amount: Amount = doc.one("Document/FIToFICstmrCdtTrf/CdtTrfTxInf/IntrBkSttlmAmt")?
```

### R32. Smaller corrections

- **Text of an element.** `one[str]` and the other text reads give the
  element's direct text and CDATA, concatenated. An element with child
  elements is `InvalidValue` there (mixed content isn't mapped, as in
  R14); `el.all_text()` gives every descendant text.
- **Work counted.** R20's budget counts bytes scanned, attributes
  inspected, conversions and predicate tests, not only nodes visited.
- **Streams from the network.** `StreamLimits` keep no total-input
  limit for files, but a reader over a socket or an HTTP body requires
  one (default 1 GiB, set lower per call), and a total-work limit.
- **Messages show no document text by default.** R6's 40-byte excerpt
  is off by default; `Limits.excerpt_bytes` turns it on for debugging.
  Messages give the path, line, column and offset only.
- **`detach()` and inherited attributes.** The copy's root gets the
  namespace bindings in scope and the inherited values of `xml:lang`,
  `xml:space` and `xml:base`.
- **Every DOCTYPE is refused,** with or without an internal subset or an
  external identifier, since DTDs aren't supported.
- **The 16-byte entry is a benchmark goal, not a constraint.** R7's
  layout is what X1 starts from. If namespace resolution or re-reading
  attributes costs too much, the entry changes and this ADR records it.
- **Canonicalization isn't encoding.** XML signatures need Exclusive
  XML Canonicalization, with its own namespace and attribute rules. It
  belongs to the signature package (B9.12), not to `encode`.
