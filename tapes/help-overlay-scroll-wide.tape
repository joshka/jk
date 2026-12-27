Output target/dogfood-artifacts/betamax/help-overlay-scroll-wide.gif
Output target/dogfood-artifacts/betamax/help-overlay-scroll-wide-final-state.json

Require cargo
Require jj

Set Shell "bash"
Set Theme "Aardvark Ink"
Set FontSize 22
Set Width 2850
Set Height 1250
Set Padding 0
Set Margin 20
Set WindowBar Colorful
Set BorderRadius 8
Set CursorBlink false
Set Framerate 15
Set KeyboardOverlay Input
Set TypingSpeed 20ms
Set WaitTimeout 30s
Env NO_COLOR "1"

Hide
Type@0ms "source \"${JK_SOURCE_REPO:-$PWD}/scripts/betamax-setup.sh\" inspection"
Enter
Wait+Screen "JK_FIXTURE_READY"
Type@0ms "clear"
Enter
Wait+Line
Show

Caption "Wide terminal around 200x50 cells: Help uses aligned columns."
Type "\"$bin\" -R \"$fixture\" -n 8"
Enter
Wait+Screen "/(?m)^ *jk( +\S+)? *$/"
Sleep 800ms
Type "?"
Wait+Screen "Open and inspect:"
Sleep 800ms
Screenshot target/dogfood-artifacts/betamax/help-overlay-scroll-wide-00-open.png
State target/dogfood-artifacts/betamax/help-overlay-scroll-wide-00-open.json

Caption "Down leaves the fitted help stable when every command is visible."
Down
Sleep 500ms
Screenshot target/dogfood-artifacts/betamax/help-overlay-scroll-wide-01-down.png
State target/dogfood-artifacts/betamax/help-overlay-scroll-wide-01-down.json

Caption ""
Escape
Sleep 300ms
Type "q"
Hide
Type "exit"
Enter
