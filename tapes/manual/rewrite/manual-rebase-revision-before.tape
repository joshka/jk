Output target/manual/manual-rebase-revision-before.mp4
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
Type@0ms "source \"${JK_SOURCE_REPO:-$PWD}/scripts/manual-fixture.sh\" rebase"
Enter
Wait+Screen "JK_MANUAL_FIXTURE_READY"
Type@0ms "jj -R \"$repo\" config set --repo revsets.log 'description(substring:\"Rebase source\") | description(substring:\"Rebase destination\") | description(substring:\"Rebase base\")'; clear; \"$bin\" -R \"$repo\" -n 8"
Enter
Wait+Screen "Rebase source"
Show
Sleep 2s
Caption "Move revision scope before the destination; the graph shows where everything would end up."
Type "ar"
Wait+Screen "add another"
Type "rB"
Type "/Rebase destination"
Sleep 1s
Screenshot target/manual/manual-rebase-revision-before-selector.png
State target/manual/manual-rebase-revision-before-selector.json
Sleep 2s
Enter
Wait+Screen "no new conflicts"
Caption "Dotted lines are not real yet. Read the command and its result, then press Enter to run it."
Sleep 1s
Screenshot target/manual/manual-rebase-revision-before-preview.png
State target/manual/manual-rebase-revision-before-preview.json
Sleep 2s
Enter
Wait+Screen "Rebased revisions"
Caption "The refreshed graph and Command History confirm the operation succeeded."
Sleep 1s
Screenshot target/manual/manual-rebase-revision-before-success.png
State target/manual/manual-rebase-revision-before-success.json
Sleep 2s
Type "gc"
Wait+Screen "command history"
Sleep 1s
Screenshot target/manual/manual-rebase-revision-before-history.png
State target/manual/manual-rebase-revision-before-history.json
Sleep 2s
Hide
Caption ""
Ctrl+c
Wait+Line
Type@0ms "source \"$source_repo/scripts/manual-assert.sh\" manual-rebase-revision-before"
Enter
Wait+Screen "MANUAL_ASSERT_OK manual-rebase-revision-before"
Type "exit"
Enter
