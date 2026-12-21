// Juvo at work on a desktop, for the README: the app's real bar, panel and
// overlay pages, each in a window of its own, over a real browser window
// (AppKit and WebKit) showing a real website, on a macOS wallpaper.
// Capturing other apps needs Screen Recording permission; a program may
// always capture its own windows, so everything in the picture is a window
// of this tool. The menu bar strip is drawn here; the rest is real.
//
//   desk <scene> <out.png> <repository folder>
//
// Needs the page server of tools/shots running on port 1431.
// Build: swiftc -O -target arm64-apple-macos14.0 desk.swift -o desk
import AppKit
import CoreImage
import WebKit

let W: CGFloat = 1280, H: CGFloat = 760
let pages = "http://localhost:1431"
let wallpaper = "/System/Library/Desktop Pictures/Sonoma.heic"

struct Scene {
    var site = "https://www.wikipedia.org/"
    /// Run in the website; answers the place of what Juvo acts on, if anything.
    var prepare = "null"
    /// What the app would tell the bar and the overlay: (event, payload).
    var updates: [(String, String)] = []
    /// Overlay marks, with RECT for the place `prepare` answered.
    var marks: String? = nil
    var pointer: CGPoint? = nil
    var panel = false
}

func place(_ selector: String, _ before: String = "") -> String {
    """
    (() => { \(before)
      const r = document.querySelector('\(selector)').getBoundingClientRect();
      return JSON.stringify({ x: r.x, y: r.y, width: r.width, height: r.height });
    })()
    """
}

let centre = "document.querySelector('#search-form').scrollIntoView({ block: 'center' });"
let fill = centre + "document.querySelector('#searchInput').value = 'Coconut';"
let ask = "Search Wikipedia for coconut"
let steps: [(String, String)] = [
    ("task", #"{"state":"thinking","request":"\#(ask)"}"#),
    ("task", #"{"state":"step","why":"Type the search","target":"textfield “Search Wikipedia”"}"#),
    ("task", #"{"state":"step","why":"Start the search","target":"button “Search”"}"#),
]
let halo = #"[{"kind":"halo","rect":RECT}]"#

let scenes: [String: Scene] = [
    "listening": Scene(
        updates: [
            ("listening", #"{"state":"listening"}"#),
            ("listening", #"{"state":"level","level":0.8}"#),
            ("listening", #"{"state":"partial","text":"Search Wikipedia for"}"#),
        ],
        pointer: CGPoint(x: 1010, y: 300)),
    "working": Scene(
        prepare: place("#search-form button[type=submit]", fill), updates: steps, marks: halo),
    "done": Scene(
        site: "https://en.wikipedia.org/wiki/Coconut",
        updates: steps + [
            ("task", #"{"state":"finished","summary":"Searched Wikipedia for coconut."}"#),
            ("task", #"{"state":"skill_offer","steps":2}"#),
        ]),
    "confirm": Scene(
        site: "https://en.wikipedia.org/w/index.php?title=Wikipedia:Sandbox&action=edit",
        prepare: place("#wpSave", "document.querySelector('#wpSave').scrollIntoView({ block: 'center' });"),
        updates: [
            ("task", #"{"state":"thinking","request":"Publish my sandbox edit"}"#),
            ("task", #"{"state":"step","why":"Publish the edit","target":"button “Publish changes”"}"#),
            ("task", #"{"state":"confirm","question":"Click “Publish changes”? (using \"Publish changes\" (publish))"}"#),
        ],
        marks: halo),
    "teach": Scene(
        prepare: place("#searchInput", centre),
        updates: [
            ("task", #"{"state":"mode","mode":"teach"}"#),
            ("task", #"{"state":"thinking","request":"Show me how to search Wikipedia"}"#),
            ("task", #"{"state":"step","why":"Type what you are looking for","target":"textfield “Search Wikipedia”"}"#),
        ],
        marks: #"[{"kind":"halo","rect":RECT},{"kind":"badge","at":BADGE,"label":"1"},{"kind":"caption","at":CAPTION,"text":"Type into “Search Wikipedia”: “Coconut”"}]"#),
    "panel": Scene(panel: true),
]

let a = CommandLine.arguments
if a.count != 4 || scenes[a[1]] == nil {
    print("usage: desk <\(scenes.keys.sorted().joined(separator: "|"))> <out.png> <repository folder>")
    exit(2)
}
let scene = scenes[a[1]]!
let out = a[2]

func fail(_ why: String) -> Never {
    FileHandle.standardError.write("desk: \(why)\n".data(using: .utf8)!)
    exit(1)
}

/// A see-through window with one of Juvo's pages in it.
func pageWindow(_ frame: NSRect, _ page: String, glass: CGFloat?, level: Int) -> (NSWindow, WKWebView) {
    let window = NSWindow(contentRect: frame, styleMask: [.borderless], backing: .buffered, defer: false)
    window.isOpaque = false
    window.backgroundColor = .clear
    window.hasShadow = false
    window.ignoresMouseEvents = true
    window.level = NSWindow.Level(level)
    let holder = NSView(frame: NSRect(origin: .zero, size: frame.size))
    holder.autoresizingMask = [.width, .height]
    if let radius = glass {
        // Filled in before the picture is taken: see `frost`.
        holder.wantsLayer = true
        holder.layer?.cornerRadius = radius
        holder.layer?.masksToBounds = true
    }
    let web = WKWebView(frame: holder.bounds)
    web.setValue(false, forKey: "drawsBackground")
    web.autoresizingMask = [.width, .height]
    holder.addSubview(web)
    window.contentView = holder
    web.load(URLRequest(url: URL(string: "\(pages)/\(page)")!))
    return (window, web)
}

final class Desk: NSObject, WKNavigationDelegate, NSToolbarDelegate {
    let origin = NSPoint(x: 60, y: 60)
    var back: NSWindow!
    var browser: NSWindow!
    var site: WKWebView!
    var overlay: (NSWindow, WKWebView)!
    var bar: (NSWindow, WKWebView)!
    var panel: (NSWindow, WKWebView)!
    var arrow: NSWindow?
    var loaded = 0
    var started = false

    func desk(_ x: CGFloat, _ top: CGFloat, _ w: CGFloat, _ h: CGFloat) -> NSRect {
        NSRect(x: origin.x + x, y: origin.y + H - top - h, width: w, height: h)
    }

    override init() {
        super.init()
        // The desktop: a wallpaper, and a menu bar strip with Juvo's icon.
        back = NSWindow(contentRect: desk(0, 0, W, H), styleMask: [.borderless], backing: .buffered, defer: false)
        back.ignoresMouseEvents = true
        let root = NSView(frame: NSRect(x: 0, y: 0, width: W, height: H))
        root.wantsLayer = true
        guard let picture = NSImage(contentsOfFile: wallpaper) else { fail("no wallpaper at \(wallpaper)") }
        root.layer?.contents = picture
        root.layer?.contentsGravity = .resizeAspectFill
        let strip = NSVisualEffectView(frame: NSRect(x: 0, y: H - 28, width: W, height: 28))
        strip.material = .titlebar
        strip.blendingMode = .withinWindow
        strip.state = .active
        strip.appearance = NSAppearance(named: .aqua)
        root.addSubview(strip)
        let icon = NSImageView(frame: NSRect(x: W - 210, y: H - 25, width: 22, height: 22))
        let mascot = URL(fileURLWithPath: a[3]).appendingPathComponent("public/juvo.png")
        guard let face = NSImage(contentsOf: mascot) else { fail("no icon at \(mascot.path)") }
        icon.image = face
        root.addSubview(icon)
        let clock = NSTextField(labelWithString: "Mon 21 Dec  10:30")
        clock.font = .systemFont(ofSize: 13, weight: .medium)
        clock.textColor = .black
        clock.sizeToFit()
        clock.setFrameOrigin(NSPoint(x: W - clock.frame.width - 16, y: H - 22))
        root.addSubview(clock)
        back.contentView = root
        back.orderFrontRegardless()

        // A real browser window on a real website.
        browser = NSWindow(
            contentRect: desk(170, 300, 940, 420),
            styleMask: [.titled, .closable, .miniaturizable, .resizable], backing: .buffered, defer: false)
        browser.appearance = NSAppearance(named: .aqua)
        browser.titleVisibility = .hidden
        browser.level = NSWindow.Level(1)
        browser.ignoresMouseEvents = true
        let toolbar = NSToolbar(identifier: "browser")
        toolbar.delegate = self
        toolbar.displayMode = .iconOnly
        browser.toolbar = toolbar
        browser.toolbarStyle = .unified
        site = WKWebView(frame: .zero)
        site.navigationDelegate = self
        browser.contentView = site
        browser.orderFrontRegardless()
        site.load(URLRequest(url: URL(string: scene.site)!))

        overlay = pageWindow(desk(0, 0, W, H), "overlay.html", glass: nil, level: 2)
        bar = pageWindow(desk((W - 720) / 2, 44, 720, 88), "bar.html", glass: 18, level: 3)
        panel = pageWindow(desk(W - 199 - 170, 34, 340, 380), "panel.html", glass: 16, level: 3)
        for (window, web) in [overlay!, bar!, panel!] {
            web.navigationDelegate = self
            window.orderFrontRegardless()
        }
        if scene.panel { bar.0.orderOut(nil) } else { panel.0.orderOut(nil) }
        // A website that never finishes loading does not hold the picture up.
        DispatchQueue.main.asyncAfter(deadline: .now() + 20) { self.start() }
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        loaded += 1
        if loaded == 4 { DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { self.start() } }
    }

    func toolbarDefaultItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        [.init("back"), .init("forward"), .flexibleSpace, .init("address"), .flexibleSpace]
    }

    func toolbarAllowedItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
        toolbarDefaultItemIdentifiers(toolbar)
    }

    func toolbar(_ toolbar: NSToolbar, itemForItemIdentifier id: NSToolbarItem.Identifier, willBeInsertedIntoToolbar flag: Bool) -> NSToolbarItem? {
        let item = NSToolbarItem(itemIdentifier: id)
        switch id.rawValue {
        case "back", "forward":
            item.image = NSImage(systemSymbolName: id.rawValue == "back" ? "chevron.left" : "chevron.right", accessibilityDescription: id.rawValue)
            item.isBordered = true
        default:
            let field = NSTextField(string: URL(string: scene.site)?.host ?? "")
            field.isEditable = false
            field.alignment = .center
            field.bezelStyle = .roundedBezel
            field.widthAnchor.constraint(equalToConstant: 420).isActive = true
            item.view = field
        }
        return item
    }

    func tell(_ web: WKWebView, _ event: String, _ payload: String) {
        web.evaluateJavaScript("void window.juvoEmit('\(event)', \(payload))", completionHandler: nil)
    }

    func start() {
        if started { return }
        started = true
        site.evaluateJavaScript(scene.prepare) { value, _ in
            // The website's own corner on the desktop, from the top left.
            let inner = self.browser.convertToScreen(self.site.convert(self.site.bounds, to: nil))
            let left = inner.minX - self.origin.x
            let top = self.origin.y + H - inner.maxY
            var rect = NSRect.zero
            if let text = value as? String, let data = text.data(using: .utf8),
               let r = try? JSONSerialization.jsonObject(with: data) as? [String: Double] {
                rect = NSRect(x: left + (r["x"] ?? 0), y: top + (r["y"] ?? 0), width: r["width"] ?? 0, height: r["height"] ?? 0)
            }
            for (event, payload) in scene.updates {
                for web in [self.bar.1, self.overlay.1, self.panel.1] { self.tell(web, event, payload) }
            }
            if let marks = scene.marks {
                let items = marks
                    .replacingOccurrences(of: "RECT", with: #"{"x":\#(rect.minX),"y":\#(rect.minY),"width":\#(rect.width),"height":\#(rect.height)}"#)
                    .replacingOccurrences(of: "BADGE", with: #"{"x":\#(rect.maxX + 22),"y":\#(rect.midY)}"#)
                    .replacingOccurrences(of: "CAPTION", with: #"{"x":\#(rect.maxX + 44),"y":\#(rect.minY - 4)}"#)
                self.tell(self.overlay.1, "overlay", #"{"items":\#(items),"origin":{"x":0,"y":0},"scale":1}"#)
            }
            if let at = scene.pointer {
                // The system's own arrow, where the user's pointer would be.
                let image = NSCursor.arrow.image
                let window = NSWindow(contentRect: self.desk(at.x, at.y, image.size.width, image.size.height), styleMask: [.borderless], backing: .buffered, defer: false)
                window.isOpaque = false
                window.backgroundColor = .clear
                window.hasShadow = false
                window.level = NSWindow.Level(4)
                window.contentView = NSImageView(image: image)
                window.orderFrontRegardless()
                self.arrow = window
                let spot = NSCursor.arrow.hotSpot
                self.tell(self.overlay.1, "pointer", #"{"at":{"x":\#(at.x + spot.x),"y":\#(at.y + spot.y)}}"#)
            }
            if scene.panel { self.tell(self.panel.1, "panel_opened", #"{"welcome":false}"#) }
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { self.fit() }
        }
    }

    /// Each of Juvo's windows is as tall as what it shows.
    func fit() {
        let (window, web, id) = scene.panel ? (panel.0, panel.1, "panel") : (bar.0, bar.1, "bar")
        web.evaluateJavaScript("document.getElementById('\(id)').getBoundingClientRect().height") { value, _ in
            if let tall = value as? Double, tall > 20 {
                var frame = window.frame
                frame.origin.y += frame.height - tall
                frame.size.height = tall
                window.setFrame(frame, display: true)
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.2) { self.capture() }
        }
    }

    var bounds: CGRect {
        let screen = NSScreen.screens[0].frame.height
        return CGRect(x: origin.x, y: screen - origin.y - H, width: W, height: H)
    }

    /// The desktop with these windows on it, back to front. Each window is
    /// captured by itself, with its shadow, and laid on the one before.
    func picture(_ windows: [NSWindow]) -> CGImage {
        let space = CGColorSpace(name: CGColorSpace.sRGB)!
        guard let canvas = CGContext(data: nil, width: Int(W), height: Int(H), bitsPerComponent: 8, bytesPerRow: 0, space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { fail("no canvas") }
        for window in windows {
            guard let image = CGWindowListCreateImage(bounds, .optionIncludingWindow, CGWindowID(window.windowNumber), []) else {
                fail("a window could not be captured")
            }
            // Juvo's own windows float: the soft shadow the system gives them.
            canvas.saveGState()
            if window === bar.0 || window === panel.0 {
                canvas.setShadow(offset: CGSize(width: 0, height: -12), blur: 32, color: CGColor(gray: 0, alpha: 0.3))
            }
            canvas.draw(image, in: CGRect(x: 0, y: 0, width: W, height: H))
            canvas.restoreGState()
        }
        return canvas.makeImage()!
    }

    /// The system gives Juvo's windows frosted glass: what is behind them,
    /// blurred. A window captured by itself has nothing behind it, so the
    /// same is made here from the picture of what is behind.
    func frost(_ window: NSWindow, behind: CGImage) {
        let f = window.frame
        let part = CGRect(x: f.minX - origin.x, y: f.minY - origin.y, width: f.width, height: f.height)
        let blurred = CIImage(cgImage: behind).clampedToExtent()
            .applyingFilter("CIGaussianBlur", parameters: ["inputRadius": 28])
            .applyingFilter("CIColorControls", parameters: ["inputSaturation": 1.5])
            .cropped(to: part)
        window.contentView?.layer?.contents = CIContext().createCGImage(blurred, from: part)
    }

    func capture() {
        let top = scene.panel ? panel.0 : bar.0
        var windows = [back!, browser!, overlay.0]
        frost(top, behind: picture(windows))
        windows.append(top)
        if let arrow { windows.append(arrow) }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) {
            let image = self.picture(windows)
            guard let png = NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:]) else { fail("no PNG") }
            do { try png.write(to: URL(fileURLWithPath: out)) } catch { fail("\(error)") }
            print("\(out) \(image.width)x\(image.height)")
            exit(0)
        }
    }
}

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let desk = Desk()
app.run()
