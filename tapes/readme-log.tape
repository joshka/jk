Output target/dogfood-artifacts/readme-media/jk-log-v4.gif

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
Show
Caption "The change under the cursor is always in view."
Sleep 1200ms
Type "j"
Sleep 900ms
Type "j"
Sleep 1200ms
Screenshot target/dogfood-artifacts/readme-media/jk-log-v4.png
Sleep 1s

Type "j"
Sleep 900ms
Caption "a changes the repository. Every row says whether it asks first."
Type "a"
Wait+Screen "rebase"
Sleep 1800ms
Screenshot target/dogfood-artifacts/readme-media/jk-act-v4.png

Caption "A rebase shows where everything would go before it runs."
Type "r"
Wait+Screen "with descendants"
Sleep 1200ms
Type "s"
Sleep 1500ms
Type "/last"
Sleep 700ms
Enter
Wait+Screen "new parent"
Sleep 2500ms
Screenshot target/dogfood-artifacts/readme-media/jk-rebase-v4.png
Caption "Enter runs it. a u undoes it."
Enter
Wait+Screen "undo"
Sleep 2500ms
Screenshot target/dogfood-artifacts/readme-media/jk-rebased-v4.png
