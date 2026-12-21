// Takes a picture of a web page as WebKit draws it, glass and all, by
// showing it in a window of its own and capturing only that window. A
// program may always capture its own windows, so this needs no Screen
// Recording permission.
//
//   shoot <url> <width> <height> <out.png> [scale]
//
// A page taller than <height> makes the window as tall as the page.
// The page says when it is ready by setting `window.juvoShotReady`.
// Build: swiftc -O -target arm64-apple-macos14.0 shoot.swift -o shoot
import AppKit
import WebKit

let a = CommandLine.arguments
guard a.count >= 5, let url = URL(string: a[1]), let w = Double(a[2]), let h = Double(a[3]) else {
    print("usage: shoot <url> <width> <height> <out.png> [scale]")
    exit(2)
}
let out = a[4]
let scale = a.count > 5 ? (Double(a[5]) ?? 1) : 1

final class Shooter: NSObject, WKNavigationDelegate {
    let window: NSWindow
    let web: WKWebView
    let out: String
    let scale: Double
    var tries = 0

    init(url: URL, w: Double, h: Double, scale: Double, out: String) {
        self.out = out
        self.scale = scale
        let size = NSRect(x: 40, y: 40, width: w * scale, height: h * scale)
        window = NSWindow(contentRect: size, styleMask: [.borderless], backing: .buffered, defer: false)
        web = WKWebView(frame: NSRect(origin: .zero, size: size.size))
        super.init()
        window.isOpaque = false
        window.backgroundColor = .clear
        window.hasShadow = false
        web.setValue(false, forKey: "drawsBackground")
        web.pageZoom = scale
        web.navigationDelegate = self
        web.autoresizingMask = [.width, .height]
        window.contentView = web
        window.orderFrontRegardless()
        web.load(URLRequest(url: url))
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) { poll() }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) { fail("\(error)") }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        fail("\(error)")
    }

    func fail(_ why: String) {
        FileHandle.standardError.write("shoot: \(why)\n".data(using: .utf8)!)
        exit(1)
    }

    func poll() {
        tries += 1
        web.evaluateJavaScript("window.juvoShotReady === true") { value, _ in
            if (value as? Bool) == true {
                self.fit()
            } else if self.tries > 100 {
                self.web.evaluateJavaScript("document.title") { title, _ in
                    self.fail("the page never said it was ready (\(title as? String ?? "?"))")
                }
            } else {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { self.poll() }
            }
        }
    }

    /// Makes the window as tall as the page, so nothing is cut off.
    func fit() {
        web.evaluateJavaScript("document.documentElement.scrollHeight") { value, _ in
            let tall = (value as? Double) ?? 0
            var frame = self.window.frame
            if tall * self.scale > frame.height {
                frame.size.height = tall * self.scale
                self.window.setFrame(frame, display: true)
            }
            // A moment for fonts, blur and the last transition.
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.0) { self.capture() }
        }
    }

    func capture() {
        let id = CGWindowID(window.windowNumber)
        guard let image = CGWindowListCreateImage(.null, .optionIncludingWindow, id, [.boundsIgnoreFraming, .bestResolution]) else {
            fail("the window could not be captured")
            return
        }
        let rep = NSBitmapImageRep(cgImage: image)
        guard let png = rep.representation(using: .png, properties: [:]) else { fail("no PNG"); return }
        do { try png.write(to: URL(fileURLWithPath: out)) } catch { fail("\(error)") }
        print("\(out) \(image.width)x\(image.height)")
        exit(0)
    }
}

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let shooter = Shooter(url: url, w: w, h: h, scale: scale, out: out)
app.run()
