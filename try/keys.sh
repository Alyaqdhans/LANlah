mkdir -p shots
cat > shots/press.swift <<'SWIFT'
import CoreGraphics
import Foundation
let source = CGEventSource(stateID: .hidSystemState)
func key(_ code: CGKeyCode, _ down: Bool) {
    CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: down)!.post(tap: .cghidEventTap)
    usleep(120_000)
}
for (code, down) in [(0x65, true), (0x65, false), (0x3b, true), (0x38, true), (0x64, true), (0x64, false), (0x38, false), (0x3b, false), (0x64, true), (0x64, false), (0x3e, true), (0x3e, false), (0x2e, true), (0x2e, false)] {
    key(CGKeyCode(code), down)
}
let at = CGEvent(source: nil)!.location
for type in [CGEventType.otherMouseDown, .otherMouseUp] {
    let event = CGEvent(mouseEventSource: source, mouseType: type, mouseCursorPosition: at, mouseButton: CGMouseButton(rawValue: 3)!)!
    event.setIntegerValueField(.mouseEventButtonNumber, value: 3)
    event.post(tap: .cghidEventTap); usleep(120_000)
}
SWIFT
swiftc -O shots/press.swift -o shots/press
target/debug/examples/listen 9 F9 Control+Shift+F8 F8 MouseBack ControlRight KeyM > shots/keys.txt 2>&1 & L=$!
sleep 2; shots/press; ps -o time= -p $L; wait $L; cat shots/keys.txt
