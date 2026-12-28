Output target/manual/startup-container.mp4

Require jj
Set Shell "bash"
Set Theme "Aardvark Ink"
Set FontSize 20
Set Width 1280
Set Height 900
Set Padding 0
Set Margin 0
Set WindowBar ""
Set BorderRadius 0
Set WindowBorder 0
Set CursorBlink false
Set Framerate 15
Set KeyboardOverlay Input
Set TypingSpeed 80ms
Set WaitTimeout 60s

Hide
Type@0ms "source \"${JK_SOURCE_REPO:-$PWD}/scripts/manual-fixture.sh\" container"
Enter
Wait+Screen "JK_FIXTURE_READY"
Type@0ms "cd \"$container_repo\"; jk() { \"$bin\" \"$@\"; }; clear"
Enter
Wait+Line
Show
Caption "This directory holds the repository, but its working copies are in directories inside it."
Type "jk"
Enter
Wait+Screen "Container workspace review"
Sleep 3s
Screenshot target/manual/startup-container-log.png
State target/manual/startup-container-log.json

Caption "jk opened the default workspace, so status shows its working copy and parent."
Type "gs"
Wait+Screen "jk  status"
Wait+Screen "Working copy  (@)"
Sleep 3s
Screenshot target/manual/startup-container-status.png
State target/manual/startup-container-status.json
Backspace
Wait+Screen "enter read"
Type "gw"
Wait+Screen "jk  workspace list"
Wait+Screen "default"
Caption "The workspace list identifies default as the active repository scope."
Sleep 3s
Screenshot target/manual/startup-container-workspace.png
State target/manual/startup-container-workspace.json
Caption ""
Hide
Ctrl+c
Sleep 300ms
Type@0ms "source \"$source_repo/scripts/manual-assert.sh\" startup-container"
Enter
Wait+Screen "MANUAL_ASSERT_OK startup-container"
