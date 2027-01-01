An HTTP/1.1 server with typed route tables. A handler is an ordinary function that takes the request's parts it needs and gives a `Response` or fails with your error type; the compiler checks each route against its handler, and `handle` answers a request in process, so routes are tested without a socket.

- `get`, `post`, `put`, `patch`, `delete` make routes; `through(guard)` puts routes behind a guard that makes their state.
- `json`, `text`, `problem` and `redirect` make responses.
- `serve` runs the routes on a port, in worker processes that restart after a crash.

Start with the [HTTP guide](../guides/http.html).
