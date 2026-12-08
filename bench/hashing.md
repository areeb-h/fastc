# Map hashing: SipHash-1-3 vs a keyed wyhash-style hash

ADR 0003 keeps SipHash-1-3 unless a keyed wyhash-style hash is clearly faster
on k7 (5M words of 2 to 5 bytes, 10,000 distinct; one `get` and one
`m[k] = v` per word, so two hashes per word).

Measured on 2026-12-06 (WSL2, gcc -O2, best of 3), with the string hash
swapped for a 64×64→128 multiply-mix keyed with the same seed:

| hash | k7 |
|---|---|
| SipHash-1-3 | 0.49–0.50 s |
| wyhash-style | 0.49–0.50 s |

No difference: hashing a short key is a small part of each lookup. The
time went to building each word, then to the map's generic copying.
SipHash-1-3 stays.

After those were fixed, k7 runs in 0.33–0.34 s against C's 0.22–0.24 s
(~1.47×) and Rust's 0.26 s, with a 2.2 MB peak, the same as C's.
