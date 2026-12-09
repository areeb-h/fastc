# AST structural verification

Iterative exhaustive traversal of syntax expressions, statements, blocks, patterns and types rejects depth above 128 or visited node count above 262144 before successful parsing reaches semantic checking. Existing parser guards remain necessary. This verifier does not bound construction or recursive destruction of rejected trees, nor checker-generated structures. Limits are provisional; local validation pending.
