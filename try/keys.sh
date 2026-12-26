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
    let held = [0x3a, 0x3d, 0x3b, 0x3e, 0x38, 0x3c].map { CGEventSource.keyState(.hidSystemState, key: CGKeyCode($0)) ? "1" : "0" }.joined()
    let hid = String(CGEventSource.flagsState(.hidSystemState).rawValue, radix: 16)
    let session = String(CGEventSource.flagsState(.combinedSessionState).rawValue, radix: 16)
    print(String(code, radix: 16), down, "marks", String(flags, radix: 16), "held", held, "flags", hid, session)
}
for (code, all, own) in [(0x3e, UInt64(0x40000), UInt64(0x2000)), (0x3b, 0x40000, 0x1), (0x3d, 0x80000, 0x40), (0x3a, 0x80000, 0x20), (0x3c, 0x20000, 0x4), (0x38, 0x20000, 0x2)] {
    key(code, true, 0); key(code, false, 0)
    key(code, true, all | own | 0x100); key(code, false, 0x100)
}
SWIFT
swiftc -O shots/press.swift -o shots/press; shots/press
