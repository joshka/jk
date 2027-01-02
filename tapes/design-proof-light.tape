Output target/dogfood-artifacts/betamax/design-proof-light.gif
Require jj
Set Shell "bash"
Set Theme "Builtin Light"
Set FontSize 20
Set Width 1400
Set Height 900
Set Padding 0
Set Margin 20
Set WindowBar Colorful
Set CursorBlink false
Set Framerate 15
Set KeyboardOverlay Off
Set TypingSpeed 20ms
Set WaitTimeout 30s
Env JK_DEMO_JJ_COLORS "1"

Hide
Type@0ms "unset NO_COLOR; source \"${JK_SOURCE_REPO:-$PWD}/scripts/betamax-setup.sh\" inspection"
Enter
Wait+Screen "JK_FIXTURE_READY"
Type@0ms "printf '\\033]10;#000000\\007\\033]11;#ffffff\\007'"
Enter
Wait
Type@0ms "clear; \"$bin\" -R \"$fixture\" -n 12"
Enter
Wait+Screen "enter read"
Show
Sleep 700ms
Screenshot target/dogfood-artifacts/betamax/design-proof-light-graph.png
State target/dogfood-artifacts/betamax/design-proof-light-graph.json

Type "?"
Wait+Screen "This screen:"
Sleep 700ms
Screenshot target/dogfood-artifacts/betamax/design-proof-light-help.png
State target/dogfood-artifacts/betamax/design-proof-light-help.json

Escape
Sleep 300ms
Type "vd"
Wait+Screen "jk  diff"
Wait+Screen "diff details"
Sleep 700ms
Screenshot target/dogfood-artifacts/betamax/design-proof-light-diff.png
State target/dogfood-artifacts/betamax/design-proof-light-diff.json

Type "gh"
Wait+Screen "enter read"
Space
Sleep 500ms
Screenshot target/dogfood-artifacts/betamax/design-proof-light-marked-graph.png
State target/dogfood-artifacts/betamax/design-proof-light-marked-graph.json
Type "j"
Type "a"
Wait+Screen "Act"
Type "s"
Wait+Screen "goes into it"
Sleep 700ms
Screenshot target/dogfood-artifacts/betamax/design-proof-light-preview.png
State target/dogfood-artifacts/betamax/design-proof-light-preview.json

Escape
Wait+Screen "enter read"
Hide
Type "q"
Wait
Type "exit"
Enter
