import AppKit

let output = CommandLine.arguments[1]
for size in [16, 32, 128, 256, 512] {
    for scale in [1, 2] {
        let pixels = size * scale
        let image = NSImage(size: NSSize(width: pixels, height: pixels))
        image.lockFocus()
        let n = CGFloat(pixels)
        NSColor(calibratedWhite: 0.97, alpha: 1).setFill()
        NSBezierPath(roundedRect: NSRect(x: n*0.055, y: n*0.055, width: n*0.89, height: n*0.89), xRadius: n*0.19, yRadius: n*0.19).fill()
        let attributes: [NSAttributedString.Key: Any] = [
            .font: NSFont(name: "HelveticaNeue-Light", size: n*0.73)!,
            .foregroundColor: NSColor(calibratedWhite: 0.14, alpha: 1)
        ]
        let text = "t" as NSString
        let bounds = text.size(withAttributes: attributes)
        text.draw(at: NSPoint(x: (n-bounds.width)/2, y: (n-bounds.height)/2 + n*0.07), withAttributes: attributes)
        image.unlockFocus()
        let bitmap = NSBitmapImageRep(data: image.tiffRepresentation!)!
        let suffix = scale == 2 ? "@2x" : ""
        try bitmap.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: "\(output)/icon_\(size)x\(size)\(suffix).png"))
    }
}
