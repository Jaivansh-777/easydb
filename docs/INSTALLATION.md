# Installation

EasyDB is built from source for now. It is tested on Linux. macOS and Windows may work but are untested.

You need:

- [Rust](https://rustup.rs) 1.89 or newer. Tests run on 1.99; older ones are untried
- [Node](https://nodejs.org) 22 or newer, to build the dashboard

In the project folder:

```sh
npm --prefix dashboard ci
npm --prefix dashboard run build
cargo install --locked --path crates/cli
easydb version
```

If the terminal says that `easydb` is an unknown command, it does not look in Cargo's folder yet. Add it once:

```sh
fish_add_path ~/.cargo/bin                                  # fish
echo 'export PATH="$HOME/.cargo/bin:$PATH"' >> ~/.bashrc    # bash, then open a new terminal
```

Build the dashboard first, because it is packed into the program. Without it, EasyDB works and says that the dashboard is not included.

## Update

Stop EasyDB, make a backup, pull the new source, then repeat the steps above. Read [CHANGELOG.md](../CHANGELOG.md) first: before 1.0 the file format can change.

## Remove

```sh
cargo uninstall easydb
```

Your data stays in its `easydb-data` folder until you delete it.
