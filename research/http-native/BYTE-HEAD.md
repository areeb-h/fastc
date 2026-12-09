# Byte-native HTTP head prototype

parse_head accepts a complete request head, excluding body, as [byte].
Returns target offsets and bounded Content-Length; no UTF-8 conversion.
Strict subset: HTTP/1.1, eight methods, ASCII unreserved path segments,
no dot segments, repeated slash, query or percent encoding. Header names
case-insensitive; only Host (localhost exactly), Content-Length and
Content-Type (application/json exactly) accepted. Reject all other headers,
including Transfer-Encoding, Connection, Upgrade and Expect. Duplicate
recognized headers rejected. QUERY requires length and JSON media type.
GET/HEAD nonempty content rejected. No body parsing or validation yet.
Limits: 32 KiB head, 8192 bytes per line excluding CRLF, 64 fields,
4096-byte path, 64 segments, 1 MiB declared content. No implicit normalization.

This intentionally excludes normal browser requests and is not a conforming
general-purpose HTTP server. A future transport must enforce exact body
length, deadlines, close on rejection, and no pipelining until specified.
The prior string request-line experiment is retained only as research;
this byte-native direction supersedes it for future integration.
No allocation-free claim: array argument lowering and bounds checks must
be inspected and measured. No tests run. No socket or compiler integration.
