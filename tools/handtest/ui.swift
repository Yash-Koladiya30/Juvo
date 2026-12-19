// Hand-testing helper for the running Juvo app on macOS.
//
// For a person, or an agent the owner has allowed to, checking the real app
// by hand. Never use it from automated tests: those must not touch the real
// mouse or keyboard (see CLAUDE.md). Needs Accessibility permission for the
// terminal or IDE that runs it.
//
//   ui tree <pid> [depth]         list elements: role, label, frame (points)
//   ui press <pid> <label> [role] AXPress the first element with that label
//   ui focus <pid> <label> <role> give that element the keyboard
//   ui focused <pid>              who has the keyboard, and is the app in front
//   ui windows <pid>              the app's windows: layer, on screen, bounds
//   ui click <x> <y>              a real left click at a point (points)
//
// Build: swiftc -O -target arm64-apple-macos14.0 ui.swift -o ui
import AppKit
import ApplicationServices
import CoreGraphics

func attr(_ e: AXUIElement, _ name: String) -> AnyObject? {
    var v: AnyObject?
    return AXUIElementCopyAttributeValue(e, name as CFString, &v) == .success ? v : nil
}

func label(_ e: AXUIElement) -> String {
    for k in ["AXTitle", "AXDescription", "AXValue", "AXHelp"] {
        if let s = attr(e, k) as? String, !s.isEmpty { return s }
    }
    return ""
}

func frame(_ e: AXUIElement) -> CGRect {
    var p = CGPoint.zero, s = CGSize.zero
    if let v = attr(e, "AXPosition") { AXValueGetValue(v as! AXValue, .cgPoint, &p) }
    if let v = attr(e, "AXSize") { AXValueGetValue(v as! AXValue, .cgSize, &s) }
    return CGRect(origin: p, size: s)
}

func children(_ e: AXUIElement) -> [AXUIElement] { (attr(e, "AXChildren") as? [AXUIElement]) ?? [] }

func walk(_ e: AXUIElement, _ depth: Int, _ max: Int, _ f: (AXUIElement, Int) -> Bool) -> Bool {
    if f(e, depth) { return true }
    if depth >= max { return false }
    for c in children(e) where walk(c, depth + 1, max, f) { return true }
    return false
}

let a = CommandLine.arguments
guard a.count > 1 else { print("usage: see the top of ui.swift"); exit(2) }
let kept = ["AXButton", "AXWindow", "AXTextField", "AXCheckBox", "AXPopUpButton", "AXTabGroup",
            "AXRadioButton", "AXLink", "AXHeading", "AXStaticText"]
switch a[1] {
case "tree":
    let app = AXUIElementCreateApplication(pid_t(a[2])!)
    let max = a.count > 3 ? Int(a[3])! : 30
    _ = walk(app, 0, max) { e, d in
        let role = (attr(e, "AXRole") as? String) ?? "?"
        let l = label(e).replacingOccurrences(of: "\n", with: " ")
        if !l.isEmpty || kept.contains(role) {
            let f = frame(e)
            print(String(repeating: " ", count: d)
                + "\(role) \"\(l.prefix(80))\" @\(Int(f.minX)),\(Int(f.minY)) \(Int(f.width))x\(Int(f.height))")
        }
        return false
    }
case "press":
    let app = AXUIElementCreateApplication(pid_t(a[2])!)
    let role = a.count > 4 ? a[4] : nil
    let found = walk(app, 0, 40) { e, _ in
        if let role = role, (attr(e, "AXRole") as? String) != role { return false }
        return label(e) == a[3] && AXUIElementPerformAction(e, "AXPress" as CFString) == .success
    }
    print(found ? "pressed" : "not found")
case "focus":
    let app = AXUIElementCreateApplication(pid_t(a[2])!)
    let found = walk(app, 0, 40) { e, _ in
        guard (attr(e, "AXRole") as? String) == a[4], label(e) == a[3] else { return false }
        return AXUIElementSetAttributeValue(e, "AXFocused" as CFString, kCFBooleanTrue) == .success
    }
    print(found ? "focused" : "not found")
case "focused":
    let pid = pid_t(a[2])!
    let app = AXUIElementCreateApplication(pid)
    let front = NSWorkspace.shared.frontmostApplication?.processIdentifier == pid
    if let e = attr(app, "AXFocusedUIElement") {
        let el = e as! AXUIElement
        print("\(front ? "front" : "behind") \((attr(el, "AXRole") as? String) ?? "?") \(label(el))")
    } else {
        print("\(front ? "front" : "behind") none")
    }
case "windows":
    let pid = Int(a[2])!
    let list = CGWindowListCopyWindowInfo([.optionAll], kCGNullWindowID) as? [[String: Any]] ?? []
    for w in list where (w[kCGWindowOwnerPID as String] as? Int) == pid {
        let b = w[kCGWindowBounds as String] as? [String: Any] ?? [:]
        let name = w[kCGWindowName as String] as? String ?? "-"
        print("id=\(w[kCGWindowNumber as String]!) name=\(name) layer=\(w[kCGWindowLayer as String]!) "
            + "onscreen=\(w[kCGWindowIsOnscreen as String] ?? false) "
            + "bounds=\(b["X"] ?? 0),\(b["Y"] ?? 0) \(b["Width"] ?? 0)x\(b["Height"] ?? 0)")
    }
case "click":
    let p = CGPoint(x: Double(a[2])!, y: Double(a[3])!)
    for t in [CGEventType.leftMouseDown, .leftMouseUp] {
        CGEvent(mouseEventSource: nil, mouseType: t, mouseCursorPosition: p, mouseButton: .left)?
            .post(tap: .cghidEventTap)
        usleep(60_000)
    }
    print("clicked")
default:
    print("unknown command")
    exit(2)
}
