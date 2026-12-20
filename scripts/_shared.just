# Shared paths, target declarations, styling, and the `list` / `menu` recipes.

PROJECT := "sonar"
export HARNESS_JUSTFILE := justfile()

# `run` targets: one per file matching this glob, named by the file stem.
EXAMPLES := "examples/*.rs"

# Phase banner. Usage in a recipe body: ^{{ BANNER }} 'title'
BANNER := "gum style --bold --foreground 212 --border rounded --border-foreground 99 --padding '0 1'"

[default]
[doc('List available recipes with groups, arguments, and descriptions')]
[group('meta')]
list:
    @^just --justfile $env.HARNESS_JUSTFILE --list --unsorted

[doc('Choose a recipe (inline gum choose; fzf if gum is missing), fill its arguments, and run it')]
[group('meta')]
[script]
menu:
    if not (is-terminal --stdin) { error make {msg: "menu needs an interactive terminal; use `just list`"} }
    let dump = (^just --justfile $env.HARNESS_JUSTFILE --dump --dump-format json | from json)
    let rows = ($dump.recipes | values
        | where {|r| not $r.private and $r.name != 'menu' }
        | each {|r|
            let group = ($r.attributes | where {|a| ($a | describe) =~ 'record' and 'group' in ($a | columns) } | get -o 0.group | default '-')
            let sig = ($r.parameters | each {|p| if $p.kind == 'singular' { $p.name } else { $'*($p.name)' } } | str join ' ')
            {name: $r.name, line: $"($r.name | fill -w 10) ($group | fill -w 7) ($sig | fill -w 8) ($r.doc | default '')", params: $r.parameters}
        })
    # Inline picker under the prompt: "label<TAB>value", only the value is returned.
    let options = ($rows | each {|r| $"($r.line)\t($r.name)" })
    let picked = (try { if (which gum | is-not-empty) {
        ^gum choose --header 'Run which recipe?' --label-delimiter "\t" --no-show-help --height 20 ...$options
    } else {
        $options | str join "\n" | ^fzf --height '~20' --reverse --no-separator --prompt 'just > ' --delimiter "\t" --with-nth 1 --accept-nth 2
    } } catch { "" })
    if ($picked | str trim | is-empty) { print 'cancelled'; exit 0 }
    let name = ($picked | str trim)
    let recipe = ($rows | where name == $name | first)
    mut args = []
    for p in $recipe.params {
        if $p.kind == 'singular' {
            let v = (^gum input --prompt $'($p.name): ' --placeholder ($p.default | default '' | into string))
            $args = ($args | append (if ($v | is-empty) { $p.default } else { $v }) | compact)
        } else {
            let v = (^gum input --prompt $'*($p.name) (space-separated, optional): ')
            $args = ($args | append ($v | split row ' ' | where {|x| $x != '' }))
        }
    }
    print $"(ansi green)> just ($name) ($args | str join ' ')(ansi reset)"
    ^just --justfile $env.HARNESS_JUSTFILE $name ...$args
