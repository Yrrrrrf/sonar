# Quality gates. None of them edits source except `fmt`, which fails after fixing.

[doc('Run formatting, lint, types, audit, and health gates')]
[group('check')]
check *args: fmt lint (types args) audit health

[doc('Verify formatting; if anything was off, format it and fail so you can review and rerun')]
[group('check')]
[script]
fmt:
    ^{{ BANNER }} 'check · fmt'
    if (^cargo fmt --all --check | complete).exit_code != 0 {
        ^cargo fmt --all
        error make {msg: "source was not formatted; `cargo fmt` fixed it. Review the diff and rerun."}
    }
    print 'formatting ok'

[doc('Clippy on every target, warnings denied')]
[group('check')]
lint:
    @^{{ BANNER }} 'check · lint'
    @^cargo clippy --all-targets --locked -- -D warnings

[doc('Type-check every target; arguments go to cargo check (e.g. --release)')]
[group('check')]
[script]
[positional-arguments]
types *args:
    def --wrapped main [...args: string] {
        ^{{ BANNER }} 'check · types'
        ^cargo check --all-targets --locked ...$args
    }

[doc('Dead-dependency audit: fail on any dependency cargo reports as unused')]
[group('check')]
[script]
audit:
    ^{{ BANNER }} 'check · audit'
    let out = (^cargo check --all-targets --locked --message-format short | complete)
    if $out.exit_code != 0 { print $out.stderr; error make {msg: "cargo check failed"} }
    let unused = ($out.stderr | lines | where {|l| $l =~ 'unused dependency' })
    if ($unused | is-not-empty) {
        $unused | each {|l| print $l } | ignore
        error make {msg: $"($unused | length) unused dependencies in Cargo.toml"}
    }
    print 'no unused dependencies'

[doc('Docs must build without warnings; report dependency and size figures')]
[group('check')]
[script]
health:
    ^{{ BANNER }} 'check · health'
    with-env {RUSTDOCFLAGS: '-D warnings'} { ^cargo doc --no-deps --locked }
    let dups = (^cargo tree --duplicates --edges normal --prefix none --locked | complete | get stdout | lines | where {|l| $l =~ '^\S+ v' } | length)
    let deps = (^cargo tree --edges normal --prefix none --no-dedupe --locked | lines | uniq | length)
    let loc = (glob '{src,examples,tests}/**/*.rs' | each {|f| open --raw $f | lines | length } | math sum)
    [[metric value]; ['crates in normal dep graph' $deps] ['duplicate crate versions' $dups] ['lines of rust (src, examples, tests)' $loc]] | table --index false | print
