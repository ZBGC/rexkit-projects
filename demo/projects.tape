# Run demo/projects.sh, which starts an isolated Rex server first.
Output demo/projects.gif
Set Shell bash
Set FontSize 16
Set Width 880
Set Height 640
Set Padding 20
Set Theme "Catppuccin Mocha"

Hide
Type "(key() { for k in $2; do rex send-key -b projects $k; sleep $1; done; }; key .2 'home down'; sleep 6; key .7 'down enter'; sleep 1.5; key .6 'down enter'; sleep 3; key .5 'home left'; sleep 2; key .5 right; key .4 'down down down down down down down down enter'; sleep 2.5; key 1 n; key .5 c) & clear" Enter
Sleep 300ms
Type "watch-projects 27" Enter
Sleep 4s
Show
Sleep 21s
