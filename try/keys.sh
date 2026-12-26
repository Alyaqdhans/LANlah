mkdir -p shots
cat > shots/press.swift <<'SWIFT'
import CoreGraphics
import Foundation
let source = CGEventSource(stateID: .hidSystemState)
func key(_ code: Int, _ down: Bool) {
    CGEvent(keyboardEventSource: source, virtualKey: CGKeyCode(code), keyDown: down)!.post(tap: .cghidEventTap)
    usleep(120_000)
}
// Everything alone, then Ctrl + Shift + F8, Cmd + M and Option on the right + M.
for code in [0x3e, 0x3b, 0x3d, 0x3a, 0x3c, 0x38, 0x65] { key(code, true); key(code, false) }
for held in [[0x3b, 0x3c, 0x64], [0x37, 0x2e], [0x3d, 0x2e]] {
    for code in held { key(code, true) }
    for code in held.reversed() { key(code, false) }
}
SWIFT
swiftc -O shots/press.swift -o shots/press
target/debug/examples/listen 9 ControlRight ControlLeft AltRight AltLeft ShiftRight ShiftLeft F9 Control+Shift+F8 F8 System+KeyM Alt+KeyM KeyM > shots/keys.txt 2>&1 & L=$!
sleep 2; shots/press; wait $L; cat shots/keys.txt
