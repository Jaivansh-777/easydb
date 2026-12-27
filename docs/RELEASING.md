# Making a release

For maintainers. Nothing here publishes by itself: the last step is yours.

1. Set the version in `Cargo.toml`, `sdk/js/package.json` and `dashboard/package.json`, then run `cargo check` so that `Cargo.lock` follows.
2. Write down what changed in [CHANGELOG.md](../CHANGELOG.md). Say clearly if the file format changed.
3. Run every check:

   ```sh
   scripts/test.sh
   ```

4. Look for dependencies with known vulnerabilities. This needs `cargo install cargo-audit --locked` once:

   ```sh
   scripts/audit.sh
   ```

5. Build the archive:

   ```sh
   scripts/release.sh
   ```

   It creates `dist/easydb-<version>-<platform>.tar.gz` and a `.sha256` file. The archive holds the program with the dashboard inside, the guides, the JavaScript SDK, the examples, the license, and the licenses of everything built into it. The script stops if it finds a database, a key or the path of your home folder.

6. Install the archive in an empty temporary home folder and follow the README with it:

   ```sh
   scripts/try-release.sh dist/easydb-*.tar.gz
   ```

7. Run `cargo bench -p easydb-engine --bench engine` and compare with [BENCHMARKS.md](BENCHMARKS.md). Look into anything that became much slower.
8. Push. CI runs all tests and keeps the archive as a build result. Use that one, because it is built on an older system. Then create the tag.

The program links to the system's C library. An archive only runs on systems with the same or a newer version of it, so CI builds on an older Ubuntu.
