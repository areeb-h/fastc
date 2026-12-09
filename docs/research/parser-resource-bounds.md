# Parser resource bounds

Shared nesting counter limits guarded expression, Pratt, block, if, pattern and type parsing to 64 active guarded calls. Interpolation subparsers inherit depth. Individual Pratt and postfix chains are limited to 64 operations. Parser error helper caps ordinary diagnostics at 128; interpolation appends and module diagnostics are not yet aggregate bounded. These provisional limits do not prove global AST depth, checker stack safety or complete resource bounds. Tests exercise deep unary, parentheses and type inputs. No syntax changes for inputs within limits.
