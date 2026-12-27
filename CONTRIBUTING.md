# Contributing

Thanks for helping. The project is in development. For anything beyond a small fix, open an issue first so the change can be discussed.

## Reporting bugs

Open an issue for a wrong or poor conversion (attach the HTML, or give the URL, with the mode and options), a crash, or a feature request. Report a suspected vulnerability privately to the repository owner, not in an issue.

## Setup

- Rust: rustup installs the toolchain pinned in `rust-toolchain.toml` automatically. The supported minimum is Rust 1.95.
- Tools: `cargo install cargo-deny --locked`; for workflow changes also `actionlint` and `zizmor`.
- Python package: Python 3.10 or newer; in `bindings/python`, a virtual environment with `pip install maturin`, then `pip install -r requirements-test.txt -r requirements-lint.txt` (pytest, ruff and mypy; both files are pinned with hashes).
- Node.js package: Node.js 22 or newer; in `bindings/node`, `npm ci --ignore-scripts`.
- Go, .NET, Java, Ruby and PHP packages: Go 1.26, the .NET 10 SDK, JDK 17 or newer (Maven comes through `./mvnw`), Ruby 3.3 or newer, PHP 8.3 or newer with the FFI extension and Composer.

## Before opening a pull request

```
cargo build --locked
cargo test --locked --workspace
cargo xtask fixtures check
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo deny --locked check
```

For the Python package (in `bindings/python`, with its virtual environment active):

```
maturin develop --release --locked
pytest
ruff format --check python tests ci
ruff check python tests ci
mypy
python -m mypy.stubtest html_to_markdown_converter._native
```

For the Node.js package (in `bindings/node`):

```
npm run build                  # the addon and index.d.ts; commit index.d.ts if it changes
npm test
npm run typecheck
npx napi create-npm-dirs && node ci/check_packages.mjs   # the packed packages, installed and tested
```

For the Go, .NET, Java, Ruby and PHP packages, build the C and Java libraries, and point the packages at them (`.dylib` on macOS, `htm.dll` and `htmjni.dll` on Windows):

```
cargo build --locked --release -p html-to-markdown-converter-ffi -p html-to-markdown-converter-jni
export HTM_LIBRARY_PATH=$PWD/target/release/libhtm.so HTM_JNI_LIBRARY_PATH=$PWD/target/release/libhtmjni.so
```

Then, in each package's folder:

```
# bindings/go
CGO_ENABLED=0 go vet ./...
CGO_ENABLED=0 go test -count=1 ./...
CGO_ENABLED=1 go test -count=1 -race ./...
go run honnef.co/go/tools/cmd/staticcheck@v0.8.2 ./...
go run golang.org/x/vuln/cmd/govulncheck@v1.11.0 ./...

# bindings/dotnet
dotnet test --solution HtmlToMarkdownConverter.sln -c Release

# bindings/java (mvnw.cmd on Windows)
./mvnw -B verify

# bindings/ruby
ruby -S rake test

# bindings/php
composer install
vendor/bin/phpunit
vendor/bin/phpstan analyse
vendor/bin/php-cs-fixer check
composer validate --strict
```

To pack the Java JAR with libraries, put them in `bindings/java/native/<platform>/`, run `ci/hash_natives.sh native`, then `./mvnw package`.

Each package's `ci/` folder also has the check that builds the package as published and installs it, as the `packages.yml` workflow runs it.

## Tests and fixtures

- Conversion behavior is tested with language-neutral cases in `fixtures/cases/<group>/<id>/`. Each holds `case.json` (described by `fixtures/schema/case.schema.json`), the input file, and the byte-exact expected Markdown of each mode. Every language package runs the same cases.
- `cargo test -p html-to-markdown-converter --test conformance` runs every case in each mode it lists, one test each, and prints a unified diff on a mismatch. `HTM_FIXTURES_DIR` points it at another fixtures directory.
- `cargo xtask fixtures check` validates the cases; `cargo xtask fixtures schema` regenerates the schema.
- `cargo xtask bless [--group GROUP] [--id ID] [--mode full|llm]` rewrites expected Markdown from the current converter. Write a new case's expected output by hand first, bless only intended changes, and review the diff like code.
- `cargo xtask convert FILE [--mode llm|full]` prints the Markdown of an HTML file.
- `cargo xtask bless help` records the `htm --help` text that the CLI's tests compare against.
- `cargo xtask schema` regenerates `schema/` (`--check` only compares); never edit those files by hand.

## Benchmarks

- `cargo bench -p html-to-markdown-converter --bench convert`: wall-clock time per input and mode (criterion); add `--features bench` to time the parse stage on its own.
- `cargo bench -p html-to-markdown-converter --bench peak_heap`: peak heap per input and mode.
- `cargo bench -p html-to-markdown-converter --bench instructions`: instruction counts under Valgrind (Linux only; needs Valgrind and `gungraun-runner` 0.20.0).
- The inputs are generated: articles of about 10 KB, 100 KB and 1 MB, and worst-case shapes such as deep nesting, long tables and very long text.
- On every pull request, CI compares the instruction counts with the base branch and fails when a benchmark needs 5% more. A pull request that costs more on purpose gets the `cost-increase` label and says why; re-run the job after adding the label.

## Fuzzing

The targets in `fuzz/fuzz_targets` run with [cargo-fuzz](https://github.com/rust-fuzz/cargo-fuzz) and a nightly toolchain, for example `cargo +nightly fuzz run convert_bytes_llm` from the repository root. No input may panic, hang or exhaust memory.

## Conventions

- Commit messages and pull-request titles follow [Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/): `feat:`, `fix:`, `docs:`, `test:`, `refactor:`, `ci:`, `build:`, `chore:`, and `!` for breaking changes.
- Structural and behavioral changes go in separate commits.
- Tests come first. Fixtures and expected output change only through `cargo xtask bless`, and their diffs are reviewed like code.
- Dependencies of anything that ships must be under MIT, Apache-2.0, BSD-3-Clause or ISC; `cargo deny --locked check` enforces it. A few other licenses are approved only for the uses `deny.toml` lists; a new use needs the maintainers' approval first. Development-only tools may have other licenses.
- After a dependency changes, `cargo xtask notices` (needs `cargo install cargo-about --locked --features cli`) rewrites `THIRD-PARTY-NOTICES.md` and the packages' copies.
- Tests never make Oxylabs requests: they clear `OXYLABS_WEB_API_KEY` and use a local stand-in for the Web API. The only exception is the live contract (`crates/core/tests/live.rs`), which makes paid requests only when run by hand with `HTM_LIVE=1` and a key.
- Do not commit keys, `.env` files or pages you captured yourself.

## License

By contributing, you agree that your work is licensed under either the Apache License, Version 2.0 or the MIT license, at your option, as the project is.
