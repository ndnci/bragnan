# Vendored crates

`rustpython-derive-impl` is version 0.6.0 from crates.io (MIT, `LICENSE`), with one change in
`src/compile_bytecode.rs`, marked `Bragnan:`. The frozen standard library is written in module
name order instead of a `HashMap`'s order, which changes with every build. With the change, the
runtime builds to the same bytes every time, so servers can check it against the SHA-256 pinned
in `../SHA256` (ADR-0049).

Drop the copy once a RustPython release writes it in a fixed order.
