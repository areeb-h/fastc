//! Native stdio LSP transport.
use std::io::{self, BufRead, Write};
use super::protocol_frame::{read_frame, write_frame};
use super::protocol_json::encode;
use super::protocol_lifecycle::{Action, State};

const HEADER_LIMIT: usize = 8192;
const BODY_LIMIT: usize = 16 * 1024 * 1024;
const NODE_LIMIT: usize = 262144;

fn serve(input: &mut impl BufRead, output: &mut impl Write) -> io::Result<i32> {
    let mut state = State::default();
    while let Some(body) = read_frame(input, HEADER_LIMIT, BODY_LIMIT)? {
        match state.dispatch(&body, BODY_LIMIT, NODE_LIMIT) {
            Action::Exit(code) => return Ok(code),
            Action::Continue(None) => {}
            Action::Publish(messages) => {
                for message in messages {
                    let body = encode(&message, BODY_LIMIT, NODE_LIMIT)
                        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "notification budget"))?;
                    write_frame(output, &body, BODY_LIMIT)?;
                }
            }
            Action::Continue(Some(reply)) => {
                let body = encode(&reply, BODY_LIMIT, NODE_LIMIT)
                    .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "response budget"))?;
                write_frame(output, &body, BODY_LIMIT)?;
            }
        }
    }
    Ok(1)
}

pub(super) fn run(args: &[String]) -> i32 {
    if !args.is_empty() {
        eprintln!("usage: fastc lsp");
        return 2;
    }
    match serve(&mut io::stdin().lock(), &mut io::stdout().lock()) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("fastc lsp: {error}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol_json::{decode, Json};

    #[test]
    fn framed_session_and_clean_exit() {
        let mut input = Vec::new();
        for body in [
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            r#"{"jsonrpc":"2.0","method":"initialized","params":{}}"#,
            "{",
            r#"{"jsonrpc":"2.0","id":2,"method":"shutdown"}"#,
            r#"{"jsonrpc":"2.0","method":"exit"}"#,
        ] {
            write_frame(&mut input, body, BODY_LIMIT).unwrap();
        }
        let mut output = Vec::new();
        assert_eq!(serve(&mut input.as_slice(), &mut output).unwrap(), 0);
        let mut output = output.as_slice();
        for expected in [
            r#"{"jsonrpc":"2.0","id":1,"result":{"capabilities":{"completionProvider":{},"textDocumentSync":{"openClose":true,"change":2}}}}"#,
            r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}"#,
            r#"{"jsonrpc":"2.0","id":2,"result":null}"#,
        ] {
            let body = read_frame(&mut output, HEADER_LIMIT, BODY_LIMIT).unwrap().unwrap();
            assert_eq!(decode(&body, BODY_LIMIT, NODE_LIMIT), decode(expected, BODY_LIMIT, NODE_LIMIT));
        }
        assert_eq!(read_frame(&mut output, HEADER_LIMIT, BODY_LIMIT).unwrap(), None);
        assert_eq!(serve(&mut &b""[..], &mut Vec::new()).unwrap(), 1);
        assert!(serve(&mut &b"Content-Length: 9\r\n\r\n{}"[..], &mut Vec::new()).is_err());
        assert_eq!(decode("null", BODY_LIMIT, NODE_LIMIT).unwrap(), Json::Null);
    }
}
