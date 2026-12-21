// Render the Finder layout and the app's original three-chevron mark at native sizes.
import AppKit

let root = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
let version = CommandLine.arguments[2]
let platformName = CommandLine.arguments[3]
let ink = NSColor(white: 0.075, alpha: 1)

func png(_ file: String, _ w: Int, _ h: Int, scale: Int, draw: () -> Void) throws {
    let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: w * scale,
        pixelsHigh: h * scale, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true,
        isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    let graphics = NSGraphicsContext(bitmapImageRep: bitmap)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = graphics
    graphics.cgContext.scaleBy(x: CGFloat(scale), y: CGFloat(scale))
    draw()
    NSGraphicsContext.restoreGraphicsState()
    bitmap.size = NSSize(width: w, height: h)
    let bytes = bitmap.representation(using: .png, properties: [:])!
    try bytes.write(to: root.appendingPathComponent(file))
}

func logo(x: CGFloat, y: CGFloat, size: CGFloat, inverted: Bool) {
    let box = NSRect(x: x, y: y, width: size, height: size)
    (inverted ? NSColor.white : ink).setFill()
    NSBezierPath(roundedRect: box, xRadius: size * 0.22, yRadius: size * 0.22).fill()
    (inverted ? ink : NSColor.white).setFill()
    func point(_ dx: CGFloat, _ dy: CGFloat) -> NSPoint {
        NSPoint(x: x + size * dx / 64, y: y + size * (64 - dy) / 64)
    }
    for top: CGFloat in [10, 23, 36] {
        let path = NSBezierPath()
        path.move(to: point(12, top + 9))
        path.line(to: point(32, top))
        path.line(to: point(52, top + 9))
        path.line(to: point(52, top + 17))
        path.line(to: point(32, top + 8))
        path.line(to: point(12, top + 17))
        path.close()
        path.fill()
    }
}

func label(_ str: String, x: CGFloat, y: CGFloat, font: NSFont,
           white: CGFloat, anchor: CGFloat = 0) {
    let attrs: [NSAttributedString.Key: Any] = [
        .font: font, .foregroundColor: NSColor(white: white, alpha: 1)
    ]
    let text = str as NSString
    let size = text.size(withAttributes: attrs)
    text.draw(at: NSPoint(x: x - anchor * size.width, y: y - size.height / 2),
              withAttributes: attrs)
}

try FileManager.default.createDirectory(at: root.appendingPathComponent("AppIcon.iconset"),
                                         withIntermediateDirectories: true)
for scale in 1...2 {
    let suffix = scale == 1 ? "" : "@2x"
    for side in [16, 32, 128, 256, 512] {
        let edge = CGFloat(side)
        try png("AppIcon.iconset/icon_\(side)x\(side)\(suffix).png", side, side, scale: scale) {
            logo(x: edge * 0.08, y: edge * 0.08, size: edge * 0.84, inverted: false)
        }
    }
    try png("background\(suffix).png", 680, 380, scale: scale) {
        let rect = NSRect(x: 0, y: 0, width: 680, height: 380)
        NSGradient(starting: NSColor(white: 0.935, alpha: 1), ending: .white)!
            .draw(in: rect, angle: 90)
        ink.setFill()
        NSBezierPath(rect: NSRect(x: 0, y: 284, width: 680, height: 96)).fill()
        logo(x: 36, y: 311, size: 42, inverted: true)
        label("LLM Installer", x: 92, y: 332, font: .systemFont(ofSize: 26, weight: .bold), white: 1)
        label(platformName, x: 642, y: 343, font: .systemFont(ofSize: 15, weight: .semibold),
              white: 1, anchor: 1)
        label("v" + version, x: 642, y: 321, font: .monospacedDigitSystemFont(ofSize: 13, weight: .regular),
              white: 0.72, anchor: 1)
        let arrow = NSBezierPath()
        arrow.lineWidth = 4
        arrow.lineCapStyle = .round
        arrow.lineJoinStyle = .round
        arrow.move(to: NSPoint(x: 300, y: 167))
        arrow.line(to: NSPoint(x: 380, y: 167))
        arrow.move(to: NSPoint(x: 364, y: 183))
        arrow.line(to: NSPoint(x: 380, y: 167))
        arrow.line(to: NSPoint(x: 364, y: 151))
        ink.setStroke()
        arrow.stroke()
        label("Drag LLM Installer into Applications", x: 340, y: 44,
              font: .systemFont(ofSize: 16, weight: .medium), white: 0.25, anchor: 0.5)
    }
}
