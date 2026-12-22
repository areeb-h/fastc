# ADR 0125: std.xml — typed decoding, queries and streaming imports

- **Status:** Proposed 2026-12-20. This text consolidates the first draft
  and five revisions made the same day (four outside reviews and a
  readability pass); the history at the end says what changed. Nothing
  here is implemented; the examples are the intended surface and have not
  been compiled.
- **Date:** 2026-12-20
- **Builds on:** ADR 0060 (the `json(…)` clause), ADR 0062 (`check:`),
  ADR 0077 (direct typed JSON decoding), ADR 0083 (`sql` blocks, `rows`,
  transaction blocks), ADR 0086 (`decimal[P, S]`), ADR 0117 (std.par),
  ADR 0126 (format blocks), ADR 0067 O5 (regions)
- **Batch:** B6 6.15 and B9 9.4 in [next-batches](../next-batches.md)

## Context

Fastc has `std.json` and no XML support. XML is still what banking
interfaces (ISO 20022), feeds, SOAP services, office formats, sitemaps,
SVG and many configuration files are written in. A program that needs it
today calls C through `extern` or parses text by hand.

Three shapes were considered with the owner:

1. A tree of `Node = Element(name, attrs, children) | Text(value)`
   walked with `match` and recursion, as most XML libraries offer.
   Rejected: the walking code is long and noisy, and every node is an
   allocation.
2. Wrapper types for the mapping (`currency: Attr[str]`). Rejected: the
   record no longer reads as data.
3. Field annotations (`@id: int`). Rejected: a language change for one
   module, mixing the data with its formats.

The design takes the remaining direction. The record is the schema, as
with `json.decode`. A format clause or block after the type says how its
fields map. Documents without a fixed shape are read with **queries**
that follow the `sql` patterns Fastc already has: `one`, `maybe` and
`all` typed by where the result goes, `$name` binding, and a streaming
`for` whose `?` covers every step.

## Decision

### 1. Typed decoding and encoding

```fastc
import std.xml

alias Amount = decimal[18, 2]

type Book(id: int, title: str, tags: [str], note: str? = none) xml {
    id: attr
    tags: each "tag"
}

type SettlementAmount(currency: str, amount: Amount) xml {
    root "IntrBkSttlmAmt"
    currency: attr "Ccy"
    amount: text
}

book: Book = xml.decode(text)?
print(xml.encode(book))
```

- `xml.decode[T: Decode](text: str, ns: [Namespace] = []) -> T fails
  XmlError` and `xml.encode[T: Encode](value: T) -> str fails XmlError`.
  The root element is the type's name with `case` applied (`Book` →
  `book`), or `root "Name"`.
- **Default mapping:** a field is a child element of its name holding its
  value as text.
- **Mapped types:**
  - `int`, the exact-width integers, `float`, `bool` and `str`;
  - `decimal[P, S]`, read exactly from the text and never through
    `float` (section 7 gives the text rules);
  - `Uuid`, as its canonical text;
  - enums (sum types without fields), by variant name;
  - records, as nested elements;
  - optionals, where an absent element is `none` or the default;
  - arrays.
- **Options**, as a clause (`xml(attrs: [id], each: [tags: "tag"])`) or
  as an ADR 0126 block (above); each means the same:
  - per field:
    - `attr` or `attr "Name"`: an attribute;
    - `text`: the element's own text;
    - `each "child"`: an array as the repeated child, with no wrapper
      (without it, an array is a wrapper element around `item`
      children);
    - `"Name"`: a rename;
    - `skip`;
    - `ns "urn:…"`: a field in another namespace;
  - per type:
    - `root "Name"`;
    - `ns "urn:…"` and `prefix "p"`;
    - `case`, `omit_none`, `deny_unknown` and `check f`, as in JSON;
    - `decimals exact` (exactly the field's scale) and
      `decimals exponent` (section 7), which may be combined.
- **The checker refuses:**
  - a mapping naming a missing field;
  - an attribute or `text` field that isn't a scalar;
  - two fields mapped to one name;
  - more than one `text` field;
  - a `text` field beside element fields.

  Each refusal gets an error golden.
- **Decoding reads straight from the text into the record,** as ADR 0077
  does for JSON, with no tree in between. `check:` invariants run as for
  JSON.
- **How often a field may appear:**

| In the document | Field | Result |
| --- | --- | --- |
| Element appears twice | scalar or record | `MultipleMatches` |
| Attribute appears twice (same namespace and local name) | any | `Malformed` |
| Missing | required | `Missing` |
| Missing | optional or with a default | `none` or the default |
| Present but empty (`<Amt/>`) | number, decimal, bool, enum, UUID | `InvalidValue` |
| Present but empty | `str` | `""` |
| Repeated | array | every occurrence, in order |
| No occurrence | array with `each` | `[]` |
| Wrapper missing | required array without `each` | `Missing` |
| Wrapper present but empty | array without `each` | `[]` |
| Wrapper appears twice | array without `each` | `MultipleMatches` |
| Other child inside a wrapper | array without `each` | skipped, or `UnknownField` with `deny_unknown` |
| Unknown element or attribute | | skipped, or `UnknownField` with `deny_unknown` |
| Required name in another namespace | | `NamespaceMismatch` |
| More digits than `decimal[P, S]` allows | | `InvalidValue`, naming `P` and `S` |
| Child elements in a scalar, or text other than whitespace beside a record's children | | `InvalidValue` |

  Leading and trailing whitespace is trimmed for number, decimal, bool,
  enum and UUID fields, and kept for `str`. Whitespace-only text between
  a record's child elements (indentation) is ignored. Types generated
  from an XSD (slice X7) also check the schema's occurrence limits, which
  take precedence over this table.
- **Encoding** writes UTF-8 with an XML declaration
  (`xml.encode_fragment` writes none). It escapes `<`, `&` and `>` in
  text and `"` in attributes, and writes every string so that decoding
  gives it back exactly:
  - in attributes, tab, line feed and carriage return are written as
    `&#9;`, `&#10;` and `&#13;`, since a literal one would be
    normalized to a space (XML 1.0 section 3.3.3);
  - in text, carriage return is written as `&#13;`, since line ends are
    normalized;
  - text that looks like an entity (`&amp;`) is escaped like any other
    `&`;
  - a character XML 1.0 doesn't allow (U+0000, most C0 controls,
    U+FFFE) can't be written, so encoding a string holding one fails
    with `InvalidValue`, naming the field. `encode` is fallible for that
    reason.

  A round-trip test encodes and decodes generated strings, including
  every control and whitespace character. A record holding a `Secret` isn't `Encode`,
  so encoding it is refused when compiling.

### 2. Parsing and namespaces

```fastc
const pacs = xml.ns("urn:iso:std:iso:20022:tech:xsd:pacs.008.001.08")
const legacy = xml.no_ns(prefix: "n")

doc = xml.parse(text, ns: [pacs, legacy])?
amount: Amount = doc.one("Document/FIToFICstmrCdtTrf/CdtTrfTxInf/IntrBkSttlmAmt")?
ref: str = doc.one("Document/n:LegacyRef")?
```

- `xml.parse(text: str, ns: [Namespace] = [], limits: Limits =
  Limits()) -> Doc fails XmlError` checks the whole document once and
  indexes it.
- **Namespaces are always resolved,** including the default `xmlns`. A
  name is its namespace URI and local name, never the document's
  prefix. An unbound prefix, or a prefix bound twice on one element, is
  `Malformed`.
- `xml.ns(uri)` and `xml.ns(uri, prefix: "p")` make namespace values,
  normally `const`s. `xml.no_ns(prefix: "n")` makes a prefix that means
  "no namespace".
- **In queries:**
  - an unprefixed element step means the namespace listed without a
    prefix, or no namespace when none is;
  - a prefixed step means its listed namespace;
  - an unprefixed attribute (`@Ccy`) is always in no namespace, and a
    prefixed one (`@h:Ccy`) uses its listed namespace.
- **A literal query's prefixes are checked when compiling** when the
  document is an immutable binding whose only value is a `parse` call
  with a literal or `const` `ns:` list, found by data flow rather than by
  being in the same function. A `mut` binding, a parameter or a field
  is checked at run time. Otherwise an unknown prefix is `NamespaceMismatch`
  at run time.
- A typed `ns "urn:…"` requires the root and every mapped child in that
  namespace, so a message of the wrong version fails before any field is
  read.
- A business message header and its document are separate documents,
  each with its own root, and are parsed separately:

```fastc
head = xml.parse(header_text, ns: [head_ns])?
doc = xml.parse(document_text, ns: [pacs])?
sender: str = head.one("AppHdr/Fr/FIId/FinInstnId/BICFI")?
```

### 3. Queries

```fastc
amount: Amount = doc.one("Document/FIToFICstmrCdtTrf/CdtTrfTxInf/IntrBkSttlmAmt")?
note: str? = doc.maybe("Document/FIToFICstmrCdtTrf/CdtTrfTxInf/RmtInf/Ustrd")?
ids: [int] = doc.all("catalog/book/@id")?
books: [Book] = doc.all("catalog/book")?
first_book: Element? = doc.first("catalog/book")?
n = doc.count("catalog/book")?
paid: Amount = doc.one("Pmt[@id = $payment_id]/Amt")?
```

| Call | No match | One match | Several matches |
| --- | --- | --- | --- |
| `one[T](path) -> T` | `Missing` | the value | `MultipleMatches` |
| `maybe[T](path) -> T?` | `none` | the value | `MultipleMatches` |
| `all[T](path) -> [T]` | `[]` | one item | every match, in order |
| `first(path) -> Element?` | `none` | the element | the first, in order |
| `count(path) -> int`, `has(path) -> bool` | `0`, `false` | `1`, `true` | the count, `true` |

- **Every query fails with `XmlError`:** a value that doesn't convert is
  `InvalidValue` (never `none`), and evaluation can exceed its limits.
- **`T` comes from where the result goes,** or is written
  (`doc.one[int]("…")`). It is any type `decode` takes, `Element` for a
  view, or `str` for text.
- **Text of an element** is its direct text and CDATA, concatenated. An
  element with child elements is `InvalidValue` when read as a scalar;
  `el.all_text()` gives every descendant text.
- **The path grammar**, a small XPath subset:
  - steps separated by `/`, relative to the document or element;
  - `//` for any depth, `*` for any element, and no `..`;
  - `@name` as the last step, for an attribute;
  - predicates on one step:
    - `[n]`, 1-based;
    - `[@a = …]`, `[child = …]` and `[@a]`;
    - comparisons `=`, `!=`, `<`, `<=`, `>` and `>=`;
  - no functions, axes, unions or nested predicates.
- **A comparison's operand matches exactly one node.** In
  `//Payment[Amount > 1000.00]`, a `Payment` with no `Amount` fails with
  `Missing` and one with two fails with `MultipleMatches`; the query
  never picks the first or the last, or matches when any qualifies.
  `[@a]` and `[child]` test for one or more. "Any" or "every" over a
  collection is left for a later revision with its own syntax.
- **Text or number, by what the comparison says:**
  - A quoted literal (`[@id = '00123']`) or a `$` value of type `str`
    compares as text, exactly, after section 7's normalization.
    Identifiers are never compared as numbers, so `'00123'` doesn't match
    `123`.
  - An unquoted number (`[Amt > 10000.50]`) or a `$` value of a number or
    decimal type compares as an exact decimal, never through `float`. A
    node whose text isn't a decimal number is `InvalidValue`, so a
    malformed amount can't drop out of a query unnoticed.
- **Paths are code, values are data:**
  - A path argument is a string literal or a `const`. An interpolated or
    computed string is refused when compiling.
  - A literal path is parsed when compiling; a bad one is an error with a
    span.
  - `$name`, `$a.field` and `$(expression)` bind values, as in `sql`
    blocks, each evaluated once where the call is written, and only on
    the right of a comparison. They are allowed only in a literal written
    at the call. A `const` path with a `$` is refused, so an exported path
    can't capture the caller's variables. Reuse goes through a function:

```fastc
fn amount_of(doc: xml.Doc, payment_id: str) -> Amount fails XmlError =
    doc.one("Pmt[@id = $payment_id]/Amt")
```

  - A tool that builds queries at run time calls `xml.path(text) -> Path
    fails XmlError` explicitly. It checks the same grammar and limits,
    and takes no `$` values.
- Whether a path matches, and how often, is known only at run time, and
  only the table above checks it.

### 4. Element views

```fastc
for book in doc.all[Element]("catalog/book")? {
    print(book.one[str]("@id")?, book.one[str]("title")?)
}
```

- An `Element` is a view into its `Doc`: the document and the element's
  position. It keeps the document alive, costs no copy, and answers the
  same queries relative to itself. It also has `name() -> XmlName`,
  `attrs() -> [XmlAttr]`, `all_text()` and `children() -> [Element]`
  for the rare loop over unknown children.
- `XmlName(ns: str?, local: str)` is an expanded name and
  `XmlAttr(name: XmlName, value: str)` an attribute, so two attributes
  with the same local name in different namespaces stay distinct; a
  string-keyed map would merge them.
- `el.detach()` copies the element's subtree into a document of its own,
  so a few small elements can outlive a large one. The copy's root gets:
  - the namespace bindings in scope, inherited ones included;
  - the inherited `xml:lang` and `xml:space`;
  - `xml:base` resolved against its ancestors, as an absolute URI.

### 5. Streaming: imports and selective reads

```fastc
# validated import: reads the whole document
transaction db as tx {
    for entry in xml.import_file[Entry](path, "Document/BkToCstmrStmt/Stmt/Ntry", ns: [camt])? {
        insert_entry(tx, entry)?
    }
}

# selective read: may stop early
for item in xml.read_file(path, "//Ntry", ns: [camt])? {
    if item.one[str]("NtryRef")? == wanted {
        found = item.detach()
        break
    }
}
```

- Both read a file through a fixed buffer and yield one matching subtree
  at a time. Like `db.rows`, each is accepted only as a `for`'s iterable,
  and its `?` covers opening, every step, decoding (with a type
  argument), and limits.
- **`import_file` must read the whole document.**
  - `break` and `return` in its loop are refused when compiling ("an
    import must read the whole document; use `read_file` to stop
    early").
  - When the loop runs out of matches, the rest of the document is read
    and checked. A problem anywhere fails the `?`.
  - `?`, `fail` and panics leave as failures. Inside a transaction they
    roll it back.
  - `catch` on an import loop's failure inside a transaction is refused,
    as `catch` on `SqlError` is (ADR 0083), so a caught failure can't let
    part of a file commit.
- **`read_file` may stop early,** and is documented as unchecked past the
  point where it stopped.
- **A whole, well-formed document isn't a valid import.** Message version,
  expected counts, control totals, duplicates and business rules are the
  application's or the ISO 20022 package's (B9 9.4) to check, inside the
  same transaction. The guide's recipe shows a control-total check before
  the transaction ends.
- **A streamed item is valid only in its iteration,** because the buffer
  is reused. The checker refuses storing, returning or capturing one,
  using the escape rules of `region` blocks. `item.detach()` or a typed
  loop keeps the data.
- **External effects inside a transactional import.** Rolling back
  doesn't undo a payment sent over the network from inside the loop.
  Once effect classes exist (B9 9.2, gap G10), a call that can reach an
  irreversible external effect inside an import loop in a transaction
  is refused unless marked; until then the guide's recipe validates and
  stages the file first and sends after the commit, through an outbox.
- Files too large for one transaction are staged into a table marked by
  import, then published in one short transaction after the loop.
- The file is closed on every way out. Network readers (`xml.read`
  over a socket or HTTP body) follow the same rules once std.net offers
  readers.

### 6. Errors

```fastc
export type XmlErrorKind = Malformed | Missing | MultipleMatches | InvalidValue
    | NamespaceMismatch | UnknownField | UnsupportedEncoding | LimitExceeded | IoFailure

export type XmlError(kind: XmlErrorKind, line: int, column: int, offset: int, path: str, message: str)
```

- Programs `match` on `kind`. `message` is for people and may change.
- `path` names where a typed decode or query failed
  (`catalog/book[2]/price`).
- **Messages include no document text by default.** `Limits.excerpt_bytes`
  turns a short excerpt on for debugging. A field mapped to a `Secret`
  never shows its value.

### 7. Text rules

- **XML 1.0, UTF-8.**
  - A `version="1.1"` declaration, or another encoding, is
    `UnsupportedEncoding`.
  - This is a documented subset, not a conforming XML processor.
  - UTF-16 and legacy encodings come through `std.encoding` (B9 9.14).
- **Line ends** are normalized as XML 1.0 section 2.11 requires.
  **Attribute values** are normalized as section 3.3.3 requires for CDATA
  attributes; with no DTD, every attribute is CDATA.
- **Character references** must name legal XML characters. The five
  predefined entities are decoded, and CDATA is text.
- **Every `<!DOCTYPE` is refused,** with or without a subset or an
  external identifier. So are `<!ENTITY` and external entities. This
  rules out external-entity reads and entity expansion by construction.
- **Decimal text** follows the XML Schema `decimal` form: an optional
  sign, digits, an optional point, and no exponent.
  - Leading zeros don't count as digits.
  - Trailing zeros past the scale are accepted when they are zeros
    (`1.2300` into `decimal[18, 2]`), unless `decimals exact` is set.
  - An exponent is refused unless the type says `decimals exponent`, for
    documents that aren't schema-checked. Its size is checked before any
    power of ten is computed.

### 8. Limits

| Limit | `Limits` (`parse`, `decode`) | `StreamLimits` (`import_file`, `read_file`) |
| --- | --- | --- |
| Total input | 64 MiB | none for files; required for network readers (default 1 GiB) |
| Memory held (index, namespace tables, parser state, normalized text, results) | 64 MiB | 8 MiB buffer plus the current subtree |
| Nodes | 4 million | 1 million per matching subtree |
| Largest matching subtree | the input | 16 MiB |
| Depth | 256 | 256 |
| Attributes per element | 1024 | 1024 |
| Name length | 1024 | 1024 |
| One text or attribute value | 16 MiB | 16 MiB |
| Results of one `all` | 1 million | |
| Path | 1024 bytes, 16 predicates | same |
| Query: nodes visited | 4 × nodes | per subtree |
| Query: bytes scanned | 4 × input | per subtree |
| Query: conversions | 1 million | per subtree |

- **What `StreamLimits` bounds:** the parser's own memory (the buffer,
  the current subtree, its index entries, namespace tables and
  normalized text). Decoded records and detached elements belong to the
  program once yielded. The parser keeps nothing from finished
  iterations, so its memory stays flat over a file of any size; an
  acceptance test streams a generated 10 GB file and checks it. What a
  loop keeps is the program's own memory.
- Each query counter is separate, so a legitimate query isn't refused for
  mixing kinds of work.
- `//` visits each node once and yields it once.
- Exceeding a limit is `LimitExceeded`, naming it. Field names of
  `Limits` and `StreamLimits` are stable.

### 9. Representation and speed

- `parse` makes two allocations: the text (or a reference to it) and one
  array of index entries. Names and texts are slices of the text.
- **The goal is a 16-byte entry:** the start offset of the start tag
  (u32), the end offset of the end tag (u32), the first child (u32) and
  the next sibling (u32). Name, attributes and text are re-read from the
  input when asked. This is a benchmark goal, not a constraint: if
  re-reading or namespace resolution costs too much, the entry grows and
  this ADR records it.
- Literal paths compile once into step programs. `count` and `has`
  allocate nothing.
- Typed decoding reuses what the JSON performance work proves:
  specialized record readers, a size-class allocator, and float and
  decimal parsing in place.
- **Benchmarks** are measured per workload, each with peak memory:
  well-formedness alone, indexing, typed decoding, selecting a few
  fields, streaming aggregation, and encoding. They are compared with
  pugixml, libxml2, Expat and quick-xml, and typed decoding with
  quick-xml's serde decoding, not with a DOM parse. Numbers go in
  `docs/performance/` with the method, before any claim.

### 10. Security process

- Any C part falls under security-guidelines section 8 and gets a
  security review.
- Fuzzing over the parser's entry points comes first; the project has
  no fuzz target yet.
- A differential comparison against libxml2, non-validating, runs on the
  W3C XML conformance suite.
- Every read is bounds-checked, and offset arithmetic is checked.

## Out of scope

Full XPath, XSLT, editing documents in place, DTD processing and XSD
validation inside std.xml. XSD is used by tooling (X7) and the ISO 20022
package. XML signatures and their canonicalization belong to the
signature package (B9 9.12), which implements the canonicalization
algorithm each protocol requires.

## Alternatives considered

- **A `Node` tree as the main API:** rejected for the walking code it
  forces and its allocations. `children()` remains for the rare case.
- **Wrapper types and field annotations:** rejected (Context). ADR 0126's
  blocks keep each field's mapping on one line without them.
- **Full XPath 1.0:** a second language to learn and to secure.
- **Binding libxml2:** a large C attack surface, global state and a
  different error model, and it would still need the typed mapping.
- **`finish()` after a streaming loop** (Revision 2): replaced by the
  `rows` pattern, so there is nothing to forget.

## Consequences

- One std module with a typed format, so the checker, `fastc docs`,
  `fastc symbols`, the editor grammar, the agent guide and the recipes
  change in each slice that ships it.
- The compiler knows `import_file` and `read_file` as it knows `rows`
  (gap G6), applies region escape rules to their items (G7), checks
  literal paths and `$` bindings (G9), and refuses `break`, `return` and
  `catch` where section 5 says.
- XML derives follow the JSON machinery, ideally through a shared format
  framework (gap G11).

## Slices and acceptance

| Slice | Scope | Acceptance includes |
| --- | --- | --- |
| X1 | Parser, namespaces, limits, errors, text rules | duplicate attributes by expanded name; `attrs()` keeps namespaced attributes apart; every DOCTYPE refused; fuzzing; W3C comparison; security review |
| X2 | Typed decoding and encoding, with decimals | section 1's table as goldens, wrapper rows included; each refusal; round trips of every control and whitespace character; an illegal character fails encoding |
| X3 | Queries: the table, text and number comparisons, `$` binding, literal paths, `xml.path` | adversarial documents evaluate in time linear in their size; a predicate operand missing or repeated fails; `'00123'` ≠ `123`; a `const` path with `$` refused |
| X4 | `import_file` and `read_file` | `break` and `return` refused in an import; a malformed end fails the import and rolls back; a caught failure refused inside a transaction; items can't escape their iteration; parser memory flat over a 10 GB file |
| X5 | Conformance and speed | section 9's benchmarks |
| X6 | UTF-16 and legacy encodings through `std.encoding` | round trips against mapping tables |
| X7 | `fastc xml types schema.xsd`, research first | the ISO 20022 sample schemas |
| X8 | Parallel decoding over std.par (after ADR 0117 P2) | same results and first error, in document order |

## Open questions

1. The array default without `each`: a wrapper with `item` children, or
   require `each` for every array.
2. Element views valid only inside a `region`, cheaper than keeping the
   document alive. This is for later.

## History

- **First draft:** typed decoding, paths with first-match getters, views,
  `xml.each`, and namespaces off by default.
- **Revision 1:** after the first outside review, getters take exactly
  one match; namespaces are always on; decimals are mapped; streaming
  became its own slice; text rules were stated; limits now bound memory.
- **Revision 2:** after the second review, a reader `finish()` checked by
  the compiler; typed errors; exact path comparisons; path parameters; a
  cardinality table; stream limits.
- **Revision 3:** after the third review, items are scoped to their
  iteration; `finish()` was described as not atomic; namespaces survive
  `detach()`; path work is budgeted; numeric predicates are strict.
- **Revision 4** (readability): the `sql` patterns (`one`, `maybe`,
  `all`, `$name`); namespaces named once; streaming as `rows`, replacing
  `finish()`.
- **Revision 5:** after the fourth review, `import_file` versus
  `read_file`; queries made fallible; text versus number comparisons;
  `$` only in literals at the call; attribute and no-namespace rules;
  no excerpts by default; every DOCTYPE refused.
- **Consolidation:** after the fifth review, this text. It also adds
  that `catch` on an import's failure inside a transaction is refused,
  that import validity needs business checks, separate query counters,
  `xml:base` resolved on `detach()`, exponents refused in XML decimals
  unless asked for, and canonicalization per protocol.
- **After a sixth review:** predicate operands must match exactly one
  node; wrapper and empty-array rows in the cardinality table, with XSD
  occurrence limits taking precedence; the encoder writes character
  references so strings round-trip, and refuses illegal characters;
  expanded names for `name()` and `attrs()`; compile-time prefix checks
  by data flow; what `StreamLimits` bounds; external effects inside a
  transactional import tied to effect classes.
