"""Exercise the real stdio executable using Python's independent JSON codec."""
import json
import subprocess
import sys
import unittest
from io import BytesIO

BIN = sys.argv.pop(1) if len(sys.argv) > 1 else "target/debug/fastc"


def frame(body):
    return b"Content-Length: %d\r\n\r\n" % len(body) + body


def message(method, **fields):
    return frame(json.dumps(dict(jsonrpc="2.0", method=method, **fields),
                            ensure_ascii=False).encode("utf-8"))


def responses(data):
    stream = BytesIO(data)
    result = []
    while stream.tell() < len(data):
        header = stream.readline()
        if not header.startswith(b"Content-Length: "):
            raise AssertionError(header)
        size = int(header.split(b":", 1)[1])
        if stream.readline() != b"\r\n":
            raise AssertionError("missing header terminator")
        body = stream.read(size)
        if len(body) != size:
            raise AssertionError("truncated response")
        result.append(json.loads(body))
    return result


def run(data):
    return subprocess.run([BIN, "lsp"], input=data, capture_output=True,
                          timeout=10, check=False)


class ProtocolTests(unittest.TestCase):
    def test_session(self):
        data = (
            message("unknown", id=0)
            + message("initialize", id="é😀", params={})
            + message("initialized", params={})
            + message("unknown", id=9007199254740993)
            + message("unknown")
            + frame(b"{")
            + message("shutdown", id=2)
            + message("unknown", id=3)
            + message("exit")
        )
        proc = run(data)
        self.assertEqual(proc.returncode, 0, proc.stderr)
        self.assertEqual(proc.stderr, b"")
        replies = responses(proc.stdout)
        self.assertEqual([r["id"] for r in replies],
                         [0, "é😀", 9007199254740993, None, 2, 3])
        self.assertTrue(all(r["jsonrpc"] == "2.0" for r in replies))
        self.assertEqual(replies[0]["error"]["code"], -32002)
        self.assertEqual(replies[1]["result"], {"capabilities": {"completionProvider": {}, "textDocumentSync": {"openClose": True, "change": 2}}})
        self.assertEqual(replies[2]["error"]["code"], -32601)
        self.assertEqual(replies[3]["error"]["code"], -32700)
        self.assertIsNone(replies[4]["result"])
        self.assertEqual(replies[5]["error"]["code"], -32600)

    def test_invalid_transport(self):
        for data in (
            b"Content-Length: 2\r\nContent-Length: 2\r\n\r\n{}",
            b"Content-Length: 16777217\r\n\r\n",
            b"Content-Length: 8\r\n\r\n{}",
            b"Content-Length: 1\r\n\r\n\xff",
            b"X: " + b"a" * 8192,
        ):
            with self.subTest(data=data[:80]):
                proc = run(data)
                self.assertEqual(proc.returncode, 1)
                self.assertEqual(proc.stdout, b"")
                self.assertTrue(proc.stderr)

    def test_exit_and_eof(self):
        for data in (b"", message("exit"), message("initialize", id=1, params={})):
            self.assertEqual(run(data).returncode, 1)


if __name__ == "__main__":
    unittest.main()
