# ADR 0126: Format blocks, each field's mapping on its own line

- **Status:** Proposed 2026-12-20. Nothing here is implemented; the
  examples are the intended surface and have not been compiled.
- **Date:** 2026-12-20
- **Builds on:** ADR 0060 (the `json(…)` clause), ADR 0061 (`visible:`
  and `writable:`), ADR 0062 (`check:`), ADR 0125 (the `xml(…)` clause)

## Context

A type's format clause lists its options by kind, so the options for one
field are spread over several lists, each repeating field names:

```fastc
type SettlementAmount(currency: str, amount: decimal[18, 2])
    xml(root: "IntrBkSttlmAmt", attrs: [currency], rename: [currency: "Ccy"], text: amount)

type Order(id: Uuid, customer_name: str, note: str? = none, internal: str = "")
    json(case: camel, rename: [customer_name: "customer"], skip: [internal], omit_none, deny_unknown)
```

To learn how `currency` is written, you read three lists. Adding a field
means editing whichever lists apply. The clauses also grow past a line,
and ISO 20022 types have many fields with several options each.

Field annotations (`@attr currency: str`) were considered with the owner
for ADR 0125 and rejected: they turn a record's fields into serialization
machinery. A format block keeps the record plain and puts the mapping
after it, one line per field.

## Decision

### 1. The block form

After a type's fields, where `json(…)` and `xml(…)` go, `json { … }` or
`xml { … }` gives the same options as a block:

```fastc
type SettlementAmount(currency: str, amount: decimal[18, 2]) xml {
    root "IntrBkSttlmAmt"
    currency: attr "Ccy"
    amount: text
}

type Order(id: Uuid, customer_name: str, note: str? = none, internal: str = "") json {
    case camel
    omit_none
    deny_unknown
    customer_name: "customer"
    internal: skip
}
```

- **A line with `field:` is about that field;** the field must exist.
  Each field has at most one line, and its words come in any order.
- **A line without a colon is about the whole type:** `case camel`,
  `omit_none`, `deny_unknown`, `check valid_order`, `root "Name"`,
  `ns "urn:…"`.
- **The block means exactly what the clause means.** Each line maps to
  one clause option, and the checker builds the same options value from
  either form. A test compiles every golden written in both forms and
  compares the derived code byte for byte.
- One type may have a `json` block and an `xml` block, or a block and the
  other format's clause. Each block applies to its own format only:
  `internal: skip` in a `json` block doesn't hide `internal` from XML,
  and a test checks that a word in one format's block changes nothing in
  the other's derived code.

### 2. The words

| Clause option | Block line |
| --- | --- |
| `case: camel` | `case camel` |
| `rename: [f: "k"]` | `f: "k"` |
| `skip: [f]` | `f: skip` |
| `omit_none` | `omit_none` |
| `deny_unknown` | `deny_unknown` |
| `check: g` | `check g` |
| `visible: [f: rule]` | `f: visible rule` |
| `writable: [f: rule]` | `f: writable rule` |
| `json(decimals: string)` and the other decimal options (ADR 0086 Revision 2) | `decimals string`, `decimals exact`, `decimals exponent`, combinable: `decimals string exact` |
| `xml(root: "R")` | `root "R"` |
| `xml(ns: "urn:…")`, `prefix: "p"` | `ns "urn:…"`, `prefix "p"` |
| `xml(attrs: [f])` | `f: attr` or `f: attr "Name"` |
| `xml(text: f)` | `f: text` |
| `xml(each: [f: "child"])` | `f: each "child"` |
| `xml(ns_of: [f: "urn:…"])` | `f: ns "urn:…"` |

Words combine on a field's line: `amount: attr "Amt" ns "urn:x"`.

The words (`case`, `skip`, `attr`, `text`, `each`, `root` and the rest)
are keywords only inside a format block, at the start of a type line or
after a field's colon. A field may be named `text` or `case`: `text:` at
the start of a line is the field.

### 3. Refusals

Refused when compiling, each with an error golden:

- a field line naming no field of the type;
- a field given two lines;
- a word that doesn't apply to the format (`attr` in `json`);
- a type option given twice;
- the combinations ADR 0125's clause already refuses (two `text`
  fields, `attr` on a record field, and the rest);
- contradictory words on one line: `attr text`, `skip` with any other
  word (`skip each "Amt"`), two names (`attr "Value" "Other"`), `each`
  on a field that isn't an array;
- an empty block.

Both forms are first turned into one format descriptor per type and
format, and every check and both code generators read only that, so the
clause and the block can't be refused differently or produce different
code. Later formats (CSV, fixed-width fields, binary protocols) would
add words to the same descriptor instead of new machinery.

### 4. Which form to write

Both stay. The guide uses the clause for one or two options
(`json(case: camel)`) and the block beyond that. `fastc fmt` keeps the
form written; it doesn't convert between them. `fastc fix` may later
offer the conversion.

## Alternatives considered

- **Field annotations** (`@attr currency: str`, or
  `currency: str xml(attr "Ccy")`): rejected with ADR 0125; they mix
  the data and its formats, and each extra format adds more to every
  field.
- **Only the block, removing the clause:** it would break every program
  using `json(…)`, and short options read fine as a clause.
- **A separate declaration** (`xml for SettlementAmount { … }`): it lets
  the mapping live in another file, which ADR 0113's module contract
  would have to allow. Reading a type would no longer show its formats.
  It can be proposed later if a type needs several XML mappings.

## Consequences

- The parser (Rust, and the self-hosted port in `compiler/`), the
  formatter and its self-hosted port, `fastc symbols` (the options per
  field) and the editor grammar change in the slice that ships this.
- The checker's option builders (`json_options.rs`, and ADR 0125's XML
  options) take both forms. Nothing after them changes.
- The guide and the recipes with long clauses move to blocks.

## Slices

1. **F1:** `json { … }` with every JSON option, the equivalence test
   and the refusal goldens.
2. **F2:** `xml { … }`, with ADR 0125 X2.
