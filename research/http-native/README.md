# Fastc-native HTTP request line experiment

This is a research component, not a server or production HTTP parser.
The input is a complete UTF-8 string containing one ASCII request line and
CRLF. Real HTTP input is bytes; a future byte-buffer interface must avoid
requiring UTF-8 for arbitrary header values or bodies. Only HTTP/1.1 and
eight exact uppercase methods are accepted, including QUERY. Target is a
restricted ASCII origin-form path; query strings, percent escapes, absolute
form and asterisk form are not supported. Dot segments and repeated slashes
are not normalized or authorized here; a later target validator must reject
them before dispatch. No headers, framing, body, sockets or dispatch.

The method classifier uses the same literal match shape as the existing
selfhost scanner. Compare canonical and FASTC_STRING_MATCH=1 builds after
confirming the current flag spelling in the CLI. Do not claim allocation
elimination until generated C and allocation measurements demonstrate it.
Use independent expected outputs, malformed lines, UTF-8 boundaries,
length limits and QUERY cases. No tests executed yet.

Next: byte-native request line and header parser, strict framing, loopback
transport, then typed handler integration. Keep one production parser;
reference implementations are test oracles, not alternate execution engines.
