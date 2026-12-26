# Git
- Never push without the user's explicit request: no branches, no tags, no forced updates. A request covers only that
  one push; ask again for the next one.
- Commits and local tags are allowed without asking. Say in the report that they are not pushed.

# Code
- Limits and lints are in `clippy.toml`, `rustfmt.toml` and `[lints]` of `Cargo.toml`. Before a commit run
  `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test`.
- An exception to a lint needs a reason: `#[expect(clippy::..., reason = "...")]`.
- Few comments: a comment usually hides a design problem, so fix the name, the type or the structure instead. A short
  docstring that says what a function does is fine.
- No code for theoretical cases: mention such a case and change the code only if the user says so.
