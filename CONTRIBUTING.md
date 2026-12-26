# Contributing

Bug reports are as useful as code. Include the query or call, what you expected and what happened.

## Set up

You need Rust 1.89 or newer and Node 22 or newer.

```sh
npm --prefix dashboard ci && npm --prefix dashboard run build
cargo build
cargo test
scripts/test.sh     # everything, including the SDK, examples and dashboard
```

To work on the dashboard, start EasyDB, then run `npm --prefix dashboard run dev`. It passes API calls to port 8080.

## Rules

- A change in behaviour needs a test that fails without it.
- Never disable a test to make a build pass.
- Changes to `pager.rs` or `btree.rs` need a recovery or random-operation test.
- A change to the grammar also changes `docs/QUERY_LANGUAGE.md`.
- After editing `sdk/js/index.js`, run `npm --prefix sdk/js run build`.
- Do not claim more in the docs than a test shows.

Report security problems privately: see [SECURITY.md](SECURITY.md).
