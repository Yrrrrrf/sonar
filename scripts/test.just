# Tests and coverage.

[doc('Run unit, integration, example-build and doc tests; `just test <filter>` selects tests')]
[group('test')]
[script]
[positional-arguments]
test *args:
    def --wrapped main [...args: string] {
        ^{{ BANNER }} 'test'
        ^cargo test --locked ...$args
    }

[doc('Coverage report via cargo-llvm-cov (in the nix dev shell)')]
[group('test')]
[script]
[positional-arguments]
coverage *args:
    def --wrapped main [...args: string] {
        ^{{ BANNER }} 'coverage'
        if (which cargo-llvm-cov | is-empty) {
            error make {msg: "cargo-llvm-cov not found; enter `nix develop` or `cargo install cargo-llvm-cov`"}
        }
        ^cargo llvm-cov --locked ...$args
    }
