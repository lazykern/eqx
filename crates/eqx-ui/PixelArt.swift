import AppKit
import CoreText
import SwiftUI

/// Departure Mono (SIL OFL 1.1), a pixel font drawn on an 11-unit grid: sizes that are
/// multiples of 11 pt land on whole pixels.
enum PixelFont {
    static let postScriptName = "DepartureMono-Regular"
    nonisolated(unsafe) private static var registered = false

    static func register() {
        guard !registered else { return }
        registered = true
        if NSFont(name: postScriptName, size: 11) != nil { return }
        var candidates: [URL] = []
        if let u = Bundle.main.url(forResource: "DepartureMono-Regular", withExtension: "otf") { candidates.append(u) }
        if let exe = Bundle.main.executableURL {
            candidates.append(exe.deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("Resources/DepartureMono-Regular.otf"))
            candidates.append(exe.deletingLastPathComponent().appendingPathComponent("DepartureMono-Regular.otf"))
        }
        for url in candidates where FileManager.default.fileExists(atPath: url.path) {
            if CTFontManagerRegisterFontsForURL(url as CFURL, .process, nil) { return }
        }
    }

    static func nsFont(_ size: CGFloat) -> NSFont {
        register()
        return NSFont(name: postScriptName, size: size) ?? .monospacedSystemFont(ofSize: size * 0.9, weight: .medium)
    }
}

extension Font {
    /// Pixel font. Use 11, 16.5, 22 or 33 so glyph pixels land on the screen grid.
    static func pixel(_ size: CGFloat) -> Font {
        PixelFont.register()
        return .custom(PixelFont.postScriptName, fixedSize: size)
    }
}

enum PixelArt {
    static func text(_ s: String, size: CGFloat, color: NSColor, template: Bool) -> NSImage {
        let font = PixelFont.nsFont(size)
        let attrs: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color]
        let str = NSAttributedString(string: s, attributes: attrs)
        let bounds = str.boundingRect(with: NSSize(width: 1000, height: 1000), options: [.usesLineFragmentOrigin])
        let w = ceil(bounds.width), h = ceil(font.ascender - font.descender)
        let img = NSImage(size: NSSize(width: w, height: h), flipped: false) { _ in
            NSGraphicsContext.current?.shouldAntialias = false
            str.draw(at: NSPoint(x: 0, y: -font.descender))
            return true
        }
        img.isTemplate = template
        return img
    }

    static func menuBarIcon() -> NSImage {
        text("eqx", size: 16.5, color: .black, template: true)
    }

    /// App icon: dark tile, pixel EQ bars, and the wordmark in the pixel font, all on one pixel unit.
    static func appIcon(size: Int) -> NSImage {
        let s = CGFloat(size)
        return NSImage(size: NSSize(width: s, height: s), flipped: false) { _ in
            let ctx = NSGraphicsContext.current
            let inset = (s * 100 / 1024).rounded()
            let tile = NSRect(x: inset, y: inset, width: s - inset * 2, height: s - inset * 2)
            NSColor(srgbRed: 0.09, green: 0.09, blue: 0.10, alpha: 1).setFill()
            NSBezierPath(roundedRect: tile, xRadius: tile.width * 0.225, yRadius: tile.width * 0.225).fill()

            ctx?.shouldAntialias = false
            let u = max((s / 41).rounded(.down), 1)
            let dim = NSColor(srgbRed: 0.24, green: 0.24, blue: 0.26, alpha: 1)
            let accent = NSColor(srgbRed: 1.00, green: 0.42, blue: 0.24, alpha: 1)
            let white = NSColor(srgbRed: 0.96, green: 0.95, blue: 0.92, alpha: 1)

            let font = PixelFont.nsFont(u * 11)
            let str = NSAttributedString(string: "eqx", attributes: [.font: font, .foregroundColor: white])
            let textW = str.size().width
            let descender = 3 * u, xHeight = 5 * u, gap = 4 * u, barsH = 9 * u
            let contentH = descender + xHeight + gap + barsH
            let bottom = (tile.minY + (tile.height - contentH) / 2).rounded()
            let baseline = bottom + descender

            let heights = [3, 6, 8, 5, 7, 4]
            let barGap = u * 3
            let barsW = CGFloat(heights.count - 1) * barGap + u
            let bx = ((s - barsW) / 2).rounded()
            let by = baseline + xHeight + gap
            for (i, h) in heights.enumerated() {
                let x = bx + CGFloat(i) * barGap
                for k in 0..<9 {
                    (k < h ? accent : (k == h ? white : dim)).setFill()
                    NSRect(x: x, y: by + CGFloat(k) * u, width: u, height: u).fill()
                }
            }
            str.draw(at: NSPoint(x: ((s - textW) / 2).rounded(), y: baseline + font.descender))
            return true
        }
    }

    /// Writes an .iconset folder for iconutil.
    static func writeIconset(to dir: URL) -> Bool {
        let specs: [(String, Int)] = [
            ("icon_16x16", 16), ("icon_16x16@2x", 32), ("icon_32x32", 32), ("icon_32x32@2x", 64),
            ("icon_128x128", 128), ("icon_128x128@2x", 256), ("icon_256x256", 256), ("icon_256x256@2x", 512),
            ("icon_512x512", 512), ("icon_512x512@2x", 1024),
        ]
        do {
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            for (name, px) in specs {
                guard let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: px, pixelsHigh: px, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0) else { return false }
                rep.size = NSSize(width: px, height: px)
                NSGraphicsContext.saveGraphicsState()
                NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
                appIcon(size: px).draw(in: NSRect(x: 0, y: 0, width: px, height: px))
                NSGraphicsContext.restoreGraphicsState()
                guard let png = rep.representation(using: .png, properties: [:]) else { return false }
                try png.write(to: dir.appendingPathComponent("\(name).png"))
            }
            return true
        } catch {
            return false
        }
    }
}

struct PixelWordmark: View {
    var size: CGFloat = 22

    var body: some View {
        Text("eqx").font(.pixel(size)).accessibilityLabel("eqx")
    }
}
