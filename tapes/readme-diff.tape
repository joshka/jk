Output target/dogfood-artifacts/readme-media/jk-diff-v4.gif

Require jj

Set Shell "bash"
Set Theme "Aardvark Ink"
Set Columns 100
Set Rows 30
Set FontSize 18
Set Padding 16
Set CursorBlink false
Set Framerate 15
Set KeyboardOverlay Input
Set TypingSpeed 24ms
Set WaitTimeout 30s

Hide
Type@0ms "source \"${JK_SOURCE_REPO:-$PWD}/scripts/betamax-setup.sh\" orchard"
Enter
Wait+Screen "JK_FIXTURE_READY"
Type@0ms "clear; exec \"$bin\" -n 9"
Enter
Wait+Screen "Add an endpoint"
Type "jj"
Sleep 400ms
Show
Caption "d opens the change at its files."
Sleep 800ms
Type "d"
Sleep 1800ms
Screenshot target/dogfood-artifacts/readme-media/jk-diff-v4.png
Type "jjjj"
Sleep 1s

Caption "f lists the files."
Type "f"
Sleep 1500ms
Screenshot target/dogfood-artifacts/readme-media/jk-files-v4.png
Type "jj"
Sleep 700ms
Enter
Sleep 1500ms

Caption "J and K read the next and previous change."
Type "J"
Sleep 2s
Screenshot target/dogfood-artifacts/readme-media/jk-next-v4.png

Caption "Esc steps back to the log."
Escape
Wait+Screen "Add an endpoint"
Sleep 1500ms
