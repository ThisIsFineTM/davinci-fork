# davinci

daVinci is being rewritten in Rust on this branch.

| Directory | Contents |
|-----------|----------|
| `c/` | The original C implementation, kept as the reference. See `c/README`. |
| `rust/` | The Rust rewrite (skeleton only so far). |
| `dv_tests/` | davinci script tests, shared by both implementations. |

## Rust

```bash
cd rust
cargo build
```

| Crate | Contents |
|-------|----------|
| `davinci-core` | Values, arrays and errors shared by every crate. |
| `davinci-io` | File format readers and writers. |
| `davinci-funcs` | Built-in functions callable from scripts. |
| `davinci-lang` | The davinci scripting language: lexer, parser, evaluator. |
| `davinci` | The command line program. |

Each module's doc comment names the C files it replaces.

## C

```bash
cd c
./configure
make
```

The C build currently fails, as it did before the move:

- `configure` and the sources expect an `iomedley/` directory that is not in the repository.
- With `--disable-iomedley`, `dvio.h` still includes `iomedley.h`, and the `strndup` prototypes in `system.h` and `func.h` conflict with the system one.
