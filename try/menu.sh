# The menu in the menu bar of a Mac, with three shades.
mkdir -p shots; app="$PWD/LANlah Desk.app"; mkdir -p "$app/Contents/MacOS"
cp target/debug/examples/desk "$app/Contents/MacOS/desk"
printf '%s\n' '<?xml version="1.0" encoding="UTF-8"?>' '<plist version="1.0"><dict><key>CFBundleIdentifier</key><string>io.github.alyaqdhans.lanlah.desk</string><key>CFBundleExecutable</key><string>desk</string><key>CFBundleName</key><string>LANlah</string><key>CFBundlePackageType</key><string>APPL</string></dict></plist>' > "$app/Contents/Info.plist"
codesign --force --sign - "$app"
osascript -e 'tell application "System Events" to tell appearance preferences to get dark mode'
for shade in usual dark light; do
  arguments=("$PWD/assets/icon/lanlah-256.png" 30); [ $shade = usual ] || arguments+=($shade)
  open -n "$app" --args "${arguments[@]}"; sleep 4
  osascript -e 'with timeout of 3 seconds' -e 'tell application "System Events" to tell process "LANlah" to click menu bar item 1 of menu bar 2' -e 'end timeout' > /dev/null 2>&1 & sleep 2
  screencapture -x "shots/$shade.png"; pkill -f "MacOS/desk"; sleep 1
done
