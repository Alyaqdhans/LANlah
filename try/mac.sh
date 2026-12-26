set -u
mkdir -p shots
say() { echo "$(date +%T) $*" | tee -a shots/log.txt; }
shot() { screencapture -x "shots/$1.png" || say "no picture of $1"; }
app="$PWD/LANlah Desk.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/debug/examples/desk "$app/Contents/MacOS/desk"
cp assets/icon/lanlah.icns "$app/Contents/Resources/"
cat > "$app/Contents/Info.plist" <<'XML'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>io.github.alyaqdhans.lanlah.desk</string>
<key>CFBundleExecutable</key><string>desk</string>
<key>CFBundleName</key><string>LANlah</string>
<key>CFBundleDisplayName</key><string>LANlah</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.6.0</string>
<key>CFBundleVersion</key><string>0.6.0</string>
<key>CFBundleIconFile</key><string>lanlah</string>
<key>LSMinimumSystemVersion</key><string>11.0</string>
</dict></plist>
XML
codesign --force --sign - "$app"; codesign -dv "$app" 2>&1 | head -5
sw_vers
shot 0-before
open -n "$app" --stdout "$PWD/shots/desk.txt" --stderr "$PWD/shots/desk-errors.txt" --args "$PWD/assets/icon/lanlah-256.png" 60
sleep 5; shot 1-first
# The system asks whether notifications are fine.
osascript -e 'tell application "System Events" to get name of every process whose background only is false' 2>&1 | tee -a shots/log.txt
osascript <<'AS' 2>&1 | tee -a shots/log.txt
tell application "System Events"
  tell process "NotificationCenter"
    set found to {}
    repeat with w in windows
      set end of found to (name of w as text) & ": " & ((role description of UI elements of w) as text)
    end repeat
    return found
  end tell
end tell
AS
sleep 5; shot 2-later
osascript <<'AS' 2>&1 | tee -a shots/log.txt
tell application "System Events"
  tell process "NotificationCenter"
    set all to entire contents of window 1
    set said to ""
    repeat with e in all
      try
        set said to said & (class of e as text) & " '" & (description of e as text) & "' '" & (name of e as text) & "'
"
      end try
    end repeat
    return said
  end tell
end tell
AS
sleep 6; shot 3-call
# The menu.
osascript -e 'tell application "System Events" to tell process "desk" to click menu bar item 1 of menu bar 2' 2>&1 | tee -a shots/log.txt &
sleep 3; shot 4-menu
osascript -e 'tell application "System Events" to key code 53' 2>&1 | tee -a shots/log.txt
sleep 1
osascript -e 'tell application "System Events" to tell process "desk" to get name of every menu item of menu 1 of menu bar item 1 of menu bar 2' 2>&1 | tee -a shots/log.txt
osascript -e 'tell application "System Events" to tell process "desk" to click menu item 1 of menu 1 of menu bar item 1 of menu bar 2' 2>&1 | tee -a shots/log.txt
sleep 1
# The Dock, and quitting.
open "$app"; sleep 2
osascript -e 'tell application id "io.github.alyaqdhans.lanlah.desk" to quit' 2>&1 | tee -a shots/log.txt
sleep 2; pgrep -fl "MacOS/desk" | tee -a shots/log.txt
shot 5-after-quit
cat shots/desk.txt shots/desk-errors.txt | tee -a shots/log.txt
pkill -f "MacOS/desk" || true
log show --last 3m --predicate 'process == "usernoted" OR process == "NotificationCenter"' --style compact 2>/dev/null | grep -i lanlah | tail -20 > shots/system.txt || true
