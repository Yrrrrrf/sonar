# CI gate, gated build, docs preview, and clean lifecycle.

[doc('Run tests first, then all check gates; arguments are cargo flags for test and types')]
[group('ci')]
ci *args: (test args) (check args)

[doc('Run CI, then build release examples and the API docs')]
[group('deploy')]
[script]
[positional-arguments]
build *args: (ci args)
    def --wrapped main [...args: string] {
        ^{{ BANNER }} 'build'
        ^cargo build --release --examples --locked ...$args
        ^cargo doc --no-deps --locked
    }

[doc('Run the gated build, then open the API docs it produced')]
[group('deploy')]
[script]
[positional-arguments]
preview *args: (build args)
    def --wrapped main [...args: string] {
        let index = ('target/doc/{{ PROJECT }}/index.html' | path expand)
        print $"docs: ($index)"
        start $index
    }

[doc('Prepare a clean workspace, then run the gated build')]
[group('deploy')]
cycle *args: prepare (build args)
