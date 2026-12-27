# Installation

EasyDB is tested on Linux. macOS and Windows may work but are untested.

## From a release archive

For 64 bit Linux on Intel or AMD. The archive contains the program with its dashboard, these guides, the JavaScript SDK and the examples. Check it, unpack it and put the program where your terminal finds it:

```sh
sha256sum -c easydb-*.tar.gz.sha256
tar xzf easydb-*.tar.gz
mkdir -p ~/.local/bin && cp easydb-*/easydb ~/.local/bin/
easydb version
```

If the program complains about `GLIBC`, your system is older than the one that built the archive. Build from source instead.

## From source

You need:

- [Rust](https://rustup.rs) 1.89 or newer. The Rust tests pass on 1.89 and 1.99
- [Node](https://nodejs.org) 22 or newer, to build the dashboard

In the project folder:

```sh
npm --prefix dashboard ci
npm --prefix dashboard run build
cargo install --locked --path crates/cli
easydb version
```

If the terminal says that `easydb` is an unknown command, it does not look in the program's folder yet. Add that folder once. For the source build it is `~/.cargo/bin`, for the archive `~/.local/bin`:

```sh
fish_add_path ~/.cargo/bin ~/.local/bin                      # fish
echo 'export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"' >> ~/.bashrc    # bash, then open a new terminal
```

Build the dashboard first, because it is packed into the program. Without it, EasyDB works and says that the dashboard is not included.

## Update

Make a backup, stop EasyDB, get the new source, then repeat the steps above. Read [CHANGELOG.md](../CHANGELOG.md) first: before 1.0 the file format can change.

## Remove

```sh
cargo uninstall easydb
```

Your data stays in its `easydb-data` folder until you delete it.
