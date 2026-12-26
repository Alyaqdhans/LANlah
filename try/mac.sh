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
ps axo pid,comm | grep -i "notif\|usernoted" | tee -a shots/log.txt
open /System/Library/CoreServices/NotificationCenter.app 2>&1 | tee -a shots/log.txt; launchctl kickstart -k "gui/$(id -u)/com.apple.notificationcenterui.agent" 2>&1 | tee -a shots/log.txt
sleep 3; ps axo pid,comm | grep -i "notif\|usernoted" | tee -a shots/log.txt
shot 0-before
open -n "$app" --stdout "$PWD/shots/desk.txt" --stderr "$PWD/shots/desk-errors.txt" --args "$PWD/assets/icon/lanlah-256.png" 60
for n in 1 2 3 4 5 6 7 8; do sleep 2; shot "1-after-$((n * 2))"; done
osascript -e 'tell application "System Events" to tell process "NotificationCenter" to get entire contents of window 1' 2>&1 | cut -c1-1500 | tee -a shots/log.txt
plutil -p ~/Library/Preferences/com.apple.ncprefs.plist 2>/dev/null | grep -B8 -A8 lanlah | tee -a shots/log.txt
sleep 4; shot 2-end
cat shots/desk.txt shots/desk-errors.txt | tee -a shots/log.txt
pkill -f "MacOS/desk" || true
log show --last 2m --predicate 'process == "usernoted" OR process == "NotificationCenter"' --style compact 2>/dev/null | grep -i "lanlah\|author" | grep -iv "pipeline" | cut -c1-400 | tail -40 > shots/system.txt || true
