# Contributing

Bug reports are as useful as code. Include the query or call, what you expected and what happened.

## Set up

You need Rust 1.89 or newer and Node 22 or newer.

```sh
npm --prefix dashboard ci && npm --prefix dashboard run build
cargo build
cargo test
scripts/test.sh     # what CI runs: lint, all tests, the SDK, examples and dashboard
```

The [architecture overview](docs/architecture/OVERVIEW.md) shows where things are.

To work on the dashboard, start EasyDB, then run `npm --prefix dashboard run dev`. It passes API calls to port 8080.

## Rules

- A change in behaviour needs a test that fails without it.
- Never disable a test to make a build pass.
- Changes to `pager.rs` or `btree.rs` need a recovery or random-operation test. `engine/tests/faults.rs` simulates power cuts and disk errors.
- Run `cargo fmt` before you commit.
- A change to the grammar also changes `docs/QUERY_LANGUAGE.md`.
- Diagrams are drawn by `scripts/diagrams.mjs`. Edit it and run it, not the SVG files.
- After editing `sdk/js/index.js`, run `npm --prefix sdk/js run build`.
- Do not claim more in the docs than a test shows. Speed claims need the command, the machine and the data.
- New dependencies need a reason and a licence that allows use under MIT terms.

By contributing you agree that your work is published under the project's [MIT license](LICENSE).

Report security problems privately: see [SECURITY.md](SECURITY.md).
