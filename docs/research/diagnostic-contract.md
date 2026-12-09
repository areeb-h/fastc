# Diagnostic contract

Status: proposed source diagnostic extension; existing CLI v1 envelope is implemented but awaiting execution validation.

Identifiers are assigned at the rule's emission site, never derived from English
messages. Unclassified diagnostics must report no rule identifier rather than
invent one. Existing invocation and I/O identifiers remain unchanged.

Initial lexer rule registry (reserved, not yet emitted):

| Identifier | Rule |
| --- | --- |
| FC_LEX_RADIX_LITERAL | Invalid hexadecimal or binary literal |
| FC_LEX_INTEGER_RANGE | Integer literal exceeds supported range |
| FC_LEX_UNTERMINATED_RAW_STRING | Raw string missing closing delimiter |
| FC_LEX_UNTERMINATED_STRING | String missing closing delimiter |
| FC_LEX_ESCAPE | Unknown string escape |
| FC_LEX_INTERPOLATION_OPEN | Unclosed interpolation |
| FC_LEX_INTERPOLATION_CLOSE | Unmatched closing brace |
| FC_LEX_UNSUPPORTED_SYNTAX | Explicitly rejected foreign syntax |
| FC_LEX_CHARACTER | Unexpected character |

Never reuse an identifier for a different rule. Message and help wording may
change independently. Add codes incrementally at actual emission sites.

Existing JSON line and col fields are one-based, columns count Unicode scalar
values, not UTF-16 units or display cells. Internal spans are UTF-8 byte offsets.
The current position mapper clamps past EOF and rounds interior UTF-8 offsets
down. Future edit spans must instead validate exact boundaries and source
revision before application. Document end-exclusive byte spans in new output.

Before adding a field to Diagnostic, audit struct literals and all constructors
across the workspace. Preserve legacy JSON exactly. Add rule codes to versioned
output only, and update process-level parity tests to compare shared fields.
Test each classified rule and unclassified fallback. Do not promote a compact
projection until the full representation is verified.

Validation gate: execute the accumulated CLI and syntax tests before further
production diagnostic schema changes. No model or tokenizer dependency.
