mkdir -p shots
cat > shots/press.swift <<'SWIFT'
import CoreGraphics
import Foundation
let source = CGEventSource(stateID: .hidSystemState)
func key(_ code: Int, _ down: Bool, _ flags: UInt64) {
    let event = CGEvent(keyboardEventSource: source, virtualKey: CGKeyCode(code), keyDown: down)!
    if flags != 0 { event.flags = CGEventFlags(rawValue: flags) }
    event.post(tap: .cghidEventTap)
    usleep(120_000)
    let held = [0x3a, 0x3d, 0x3b, 0x3e].map { CGEventSource.keyState(.hidSystemState, key: CGKeyCode($0)) }
    print(String(code, radix: 16), down, held)
}
// The right ones, first without and then with the marks that a real keyboard sends.
for (code, all, own) in [(0x3e, UInt64(0x40000), UInt64(0x2000)), (0x3d, UInt64(0x80000), UInt64(0x40))] {
    key(code, true, 0); key(code, false, 0)
    key(code, true, all | own | 0x100); key(code, false, 0x100)
}
SWIFT
swiftc -O shots/press.swift -o shots/press
target/debug/examples/listen 7 ControlRight AltRight > shots/keys.txt 2>&1 & L=$!
sleep 2; shots/press; wait $L; cat shots/keys.txt
