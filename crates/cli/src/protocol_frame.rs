//! LSP stream framing, independent of JSON and compiler state.
use std::io::{self, BufRead, Write};

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// Read one frame. Any error is terminal for this stream; do not resynchronize.
pub fn read_frame(input: &mut impl BufRead, max_header: usize, max_body: usize)
    -> io::Result<Option<String>> {
    let mut header = Vec::new();
    loop {
        let available = input.fill_buf()?;
        if available.is_empty() {
            return if header.is_empty() { Ok(None) }
                else { Err(io::ErrorKind::UnexpectedEof.into()) };
        }
        let byte = available[0];
        input.consume(1);
        if header.len() == max_header { return Err(invalid("header limit")); }
        header.push(byte);
        if header.ends_with(b"\r\n\r\n") { break; }
    }
    if !header.is_ascii() { return Err(invalid("non-ASCII header")); }
    let header = std::str::from_utf8(&header).map_err(|_| invalid("invalid header"))?;
    let mut length = None;
    for line in header[..header.len()-4].split("\r\n") {
        let (name, value) = line.split_once(':').ok_or_else(|| invalid("malformed header"))?;
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || value.bytes().any(|b| b.is_ascii_control() && b != b'\t') {
            return Err(invalid("malformed header"));
        }
        if name.eq_ignore_ascii_case("Content-Length") {
            let value = value.trim_matches([' ', '\t']);
            if length.is_some() || value.is_empty() || !value.bytes().all(|b| b.is_ascii_digit()) {
                return Err(invalid("invalid content length"));
            }
            length = Some(value.parse::<usize>().map_err(|_| invalid("length overflow"))?);
        }
    }
    let length = length.ok_or_else(|| invalid("missing content length"))?;
    if length == 0 || length > max_body { return Err(invalid("body limit")); }
    let mut body = vec![0; length];
    input.read_exact(&mut body)?;
    String::from_utf8(body).map(Some).map_err(|_| invalid("invalid UTF-8"))
}

pub fn write_frame(output: &mut impl Write, body: &str, max_body: usize) -> io::Result<()> {
    if body.is_empty() || body.len() > max_body { return Err(invalid("body limit")); }
    write!(output, "Content-Length: {}\r\n\r\n", body.len())?;
    output.write_all(body.as_bytes())?;
    output.flush()
}

#[test]
fn roundtrip_multiple_unicode_frames() {
    let mut bytes = Vec::new();
    write_frame(&mut bytes, "{\"text\":\"é😀\"}", 128).unwrap();
    write_frame(&mut bytes, "{}", 128).unwrap();
    let mut input = std::io::BufReader::with_capacity(1, bytes.as_slice());
    assert_eq!(read_frame(&mut input, 128, 128).unwrap().as_deref(), Some("{\"text\":\"é😀\"}"));
    assert_eq!(read_frame(&mut input, 128, 128).unwrap().as_deref(), Some("{}"));
    assert_eq!(read_frame(&mut input, 128, 128).unwrap(), None);
}

#[test]
fn rejects_malformed_and_truncated_frames() {
    for bytes in [
        &b"Content-Length: 2\r\nContent-Length: 2\r\n\r\n{}"[..],
        b"Content-Length: +2\r\n\r\n{}",
        b"Content-Length: 99999999999999999999999999\r\n\r\n",
        b"Content-Length: 129\r\n\r\n",
        b"Content-Length: 2\r\n\r\n{",
        b"Content-Length: 1\r\n\r\n\xff",
        b"Other: 2\r\n\r\n{}",
        b"Content-Length: 2\r\n",
        b"Content-Length: 0\r\n\r\n",
    ] {
        assert!(read_frame(&mut &bytes[..], 128, 128).is_err());
    }
    assert!(read_frame(&mut &b"Content-Length: 2\r\n\r\n{}"[..], 8, 128).is_err());
    let mut output = Vec::new();
    assert!(write_frame(&mut output, "{}", 1).is_err());
    assert!(output.is_empty());
}
