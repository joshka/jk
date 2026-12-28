Output target/manual/manual-rebase-forecast.mp4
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
Type@0ms "source \"${JK_SOURCE_REPO:-$PWD}/scripts/manual-fixture.sh\" rebase-conflict"
Enter
Wait+Screen "JK_MANUAL_FIXTURE_READY"
Type@0ms "clear; \"$bin\" -R \"$repo\" -n 8"
Enter
Wait+Screen "Rebase source"
Show
Sleep 2s
Caption "The forecast names new conflicts before you run anything."
Type "ar"
Wait+Screen "add another"
Type "/Rival"
Enter
Wait+Screen "conflict"
Wait+Screen "new parent"
Sleep 1s
Screenshot target/manual/manual-rebase-forecast-conflict.png
State target/manual/manual-rebase-forecast-conflict.json
Sleep 2s
Caption "Press Space to keep a destination, then choose another to make a merge."
Escape
Type "/Rebase destination"
Enter
Wait+Screen "no new conflicts"
Space
Escape
Type "/Rebase sibling"
Enter
Wait+Screen /-o [a-z]+ -o [a-z]+/
Wait+Screen "no new conflicts"
Sleep 1s
Screenshot target/manual/manual-rebase-forecast-merge.png
State target/manual/manual-rebase-forecast-merge.json
Sleep 2s
Enter
Wait+Screen "Rebased revisions"
Sleep 1s
Screenshot target/manual/manual-rebase-forecast-success.png
State target/manual/manual-rebase-forecast-success.json
Sleep 2s
Hide
Caption ""
Type "q"
Wait+Line
Type@0ms "source \"$source_repo/scripts/manual-assert.sh\" manual-rebase-forecast"
Enter
Wait+Screen "MANUAL_ASSERT_OK manual-rebase-forecast"
Type "exit"
Enter
