# Development: run an example, reset and rebuild local dependency state.

[doc('Run an example in release mode: `just run [name] [-- args]`; no name opens a picker')]
[group('dev')]
[script]
[positional-arguments]
run *args:
    def --wrapped main [...args: string] {
        let targets = (glob '{{ EXAMPLES }}' | each {|f|
            let doc = (open --raw $f | lines | where {|l| $l starts-with '//!' } | get -o 0 | default '' | str replace -r '^//!\s*' '')
            {name: ($f | path parse | get stem), doc: $doc}
        } | sort-by name)
        if ($targets | is-empty) { error make {msg: "no examples match `{{ EXAMPLES }}`"} }

        let named = (($args | is-not-empty) and not ($args.0 | str starts-with '-'))
        let rest = (if $named { $args | skip 1 } else { $args } | skip while {|a| $a == '--' })
        let name = if $named {
            $args.0
        } else if ($targets | length) == 1 {
            $targets.0.name
        } else if not (is-terminal --stdin) {
            error make {msg: $"several examples, none named; pick one of: ($targets.name | str join ', ')"}
        } else {
            # Inline picker under the prompt: "label<TAB>value", only the value is returned.
            let options = ($targets | each {|t| $"($t.name | fill -w 10) ($t.doc)\t($t.name)" })
            let picked = (try { if (which gum | is-not-empty) {
                ^gum choose --header 'Run which example?' --label-delimiter "\t" --no-show-help ...$options
            } else {
                $options | str join "\n" | ^fzf --height '~12' --reverse --no-separator --prompt 'example > ' --delimiter "\t" --with-nth 1 --accept-nth 2
            } } catch { "" })
            if ($picked | str trim | is-empty) { print 'cancelled'; exit 0 }
            $picked | str trim
        }
        if $name not-in $targets.name {
            error make {msg: $"unknown example `($name)`; available: ($targets.name | str join ', ')"}
        }
        ^{{ BANNER }} $"run · ($name)"
        ^cargo run --release --example $name -- ...$rest
    }

[doc('Remove build output (target/)')]
[group('dev')]
prune:
    @^{{ BANNER }} 'prune'
    @^cargo clean

[doc('Prune, then fetch the locked dependency set')]
[group('dev')]
prepare: prune
    @^{{ BANNER }} 'prepare'
    @^cargo fetch --locked
