Structured logs for services, checked when compiling. `log.info("charging {id}", event: "payment.charge")` writes one JSON line with the message, the event name and each hole as a field; the compiler refuses a hole whose type can't be logged, such as a `Secret`.

Lines go to stderr; `FASTC_LOG` sets the level per module. Under `serve` each line carries the request's ID. See [Logging and secrets](../guides/logging.html).
