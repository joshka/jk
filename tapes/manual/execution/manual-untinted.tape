Output target/manual/manual-untinted.mp4
Require jj
Set Shell "bash"
Set Theme "Aardvark Ink"
Set FontSize 20
Set Width 1400
Set Height 900
Set Padding 0
Set Margin 20
Set WindowBar Colorful
Set CursorBlink false
Set Framerate 15
Set KeyboardOverlay Input
Set TypingSpeed 80ms
Set WaitTimeout 45s

Hide
Type@0ms "source \"${JK_SOURCE_REPO:-$PWD}/scripts/manual-fixture.sh\" squash"
Enter
Wait+Screen "JK_MANUAL_FIXTURE_READY"
Type@0ms "clear; JK_TINTS=off \"$bin\" -R \"$repo\" -n 8"
Enter
Wait+Screen "Squash source"
Show
Sleep 2s
Caption "Some terminals don't report their colors. There, squash is reviewed as a command."
Type " "
Type "j"
Type "as"
Wait+Screen "Source 1:"
Sleep 1s
Screenshot target/manual/manual-untinted-squash.png
State target/manual/manual-untinted-squash.json
Sleep 2s
Escape
Type " "
Caption "So is rebase, after its destination is chosen from a list."
Type "ar"
Wait+Screen "Choose rebase destination"
Sleep 1s
Screenshot target/manual/manual-untinted-rebase.png
State target/manual/manual-untinted-rebase.json
Sleep 2s
Escape
Wait+Screen "enter read"
Caption "Undo shows its command without a graph."
Type "au"
Wait+Screen "jj undo"
Sleep 1s
Screenshot target/manual/manual-untinted-undo.png
State target/manual/manual-untinted-undo.json
Sleep 2s
Escape
Wait+Screen "enter read"
Hide
Caption ""
Type "q"
Wait+Line
Type@0ms "source \"$source_repo/scripts/manual-assert.sh\" manual-untinted"
Enter
Wait+Screen "MANUAL_ASSERT_OK manual-untinted"
Type "exit"
Enter
