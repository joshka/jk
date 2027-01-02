Output target/manual/inspect-read-change.mp4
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
Type@0ms "source \"${JK_SOURCE_REPO:-$PWD}/scripts/manual-fixture.sh\" changes"
Enter
Wait+Screen "JK_MANUAL_FIXTURE_READY"
Type@0ms "clear; \"$bin\" -R \"$repo\" -n 8"
Enter
Wait+Screen "Experiment with forecast caching"
Show
Sleep 2s
Caption "Enter reads the selected change on the whole screen, from its description down."
Enter
Wait+Screen "Esc back"
Sleep 1s
Screenshot target/manual/inspect-read-change-description.png
State target/manual/inspect-read-change-description.json
Sleep 2s
Caption "d goes to the first file. Added and removed lines keep the colors of their code."
Type "d"
Wait+Screen "src/cache.js"
Sleep 1s
Screenshot target/manual/inspect-read-change-files.png
State target/manual/inspect-read-change-files.json
Sleep 2s
Caption "s puts the old and new text side by side."
Type "s"
Sleep 1s
Screenshot target/manual/inspect-read-change-side-by-side.png
State target/manual/inspect-read-change-side-by-side.json
Sleep 2s
Type "s"
Caption "J and K go to the next and previous change without returning to the log."
Type "J"
Wait+Screen "Configure request timeouts"
Sleep 1s
Screenshot target/manual/inspect-read-change-next.png
State target/manual/inspect-read-change-next.json
Sleep 2s
Type "K"
Wait+Screen "Experiment with forecast caching"
Caption "/ finds text in the change, in capitals or not."
Type "/"
Type "map"
Enter
Wait+Screen "new Map"
Sleep 1s
Screenshot target/manual/inspect-read-change-search.png
State target/manual/inspect-read-change-search.json
Sleep 2s
Caption "Escape clears the search, then returns to the log. Reading changes nothing."
Escape
Wait+Screen "Esc back"
Sleep 1s
Escape
Wait+Screen "enter read"
Sleep 2s
Hide
Caption ""
Type "q"
Wait+Line
Type@0ms "source \"$source_repo/scripts/manual-assert.sh\" inspect-read-change"
Enter
Wait+Screen "MANUAL_ASSERT_OK inspect-read-change"
Type "exit"
Enter
