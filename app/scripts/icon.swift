// Draws the app icon: a map of tiles, one of them on its way out. `swift icon.swift OUT.png`
import AppKit

let px = 1024
let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: px, pixelsHigh: px, bitsPerSample: 8,
    samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
func rgb(_ h: Int) -> NSColor {
    NSColor(srgbRed: CGFloat(h >> 16 & 255) / 255, green: CGFloat(h >> 8 & 255) / 255, blue: CGFloat(h & 255) / 255, alpha: 1)
}
func box(_ x: CGFloat, _ y: CGFloat, _ w: CGFloat, _ h: CGFloat, _ r: CGFloat, _ c: Int) {
    rgb(c).setFill()
    NSBezierPath(roundedRect: NSRect(x: x, y: y, width: w, height: h), xRadius: r, yRadius: r).fill()
}
let plate = NSBezierPath(roundedRect: NSRect(x: 100, y: 100, width: 824, height: 824), xRadius: 186, yRadius: 186)
let shadow = NSShadow()
shadow.shadowBlurRadius = 24
shadow.shadowOffset = NSSize(width: 0, height: -10)
shadow.shadowColor = NSColor.black.withAlphaComponent(0.3)
NSGraphicsContext.saveGraphicsState()
shadow.set()
rgb(0x1a201c).setFill()
plate.fill()
NSGraphicsContext.restoreGraphicsState()
plate.addClip()
box(196, 512, 350, 316, 44, 0xd9821b)
box(570, 652, 258, 176, 40, 0x1f9d6b)
box(570, 512, 258, 116, 36, 0xb2478f)
// The one that fell out of the row below.
let t = NSAffineTransform()
t.translateX(by: 560, yBy: 262)
t.rotate(byDegrees: -14)
t.concat()
box(-150, -130, 300, 260, 44, 0x2b6cc4)
try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: CommandLine.arguments[1]))
