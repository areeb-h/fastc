// Fails unless the WebAssembly file given can never have more than 512 MiB.
const { readFileSync } = require("node:fs");
const file = process.argv[2];
const { memory } = new WebAssembly.Instance(new WebAssembly.Module(readFileSync(file)), {}).exports;
try {
  memory.grow(8192 - memory.buffer.byteLength / 65536 + 1);
} catch {
  process.exit(0);
}
console.error(`${file} may grow past 512 MiB: is RUSTFLAGS set?`);
process.exit(1);
