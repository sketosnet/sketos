// Render the house and flame from the console mark at every Finder resolution.
import AppKit

func draw(_ pixels: Int, _ path: String) throws {
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    let ctx = CGContext(data: nil, width: pixels, height: pixels, bitsPerComponent: 8,
        bytesPerRow: pixels * 4, space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    let s = CGFloat(pixels) / 1024
    ctx.translateBy(x: 0, y: CGFloat(pixels))
    ctx.scaleBy(x: s, y: -s)
    func gradient(_ a: CGColor, _ b: CGColor, from: CGFloat, to: CGFloat) {
        let shade = CGGradient(colorsSpace: space, colors: [a, b] as CFArray, locations: nil)!
        ctx.drawLinearGradient(shade, start: CGPoint(x: 512, y: from), end: CGPoint(x: 512, y: to),
                               options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
    }
    let tile = CGPath(roundedRect: CGRect(x: 100, y: 100, width: 824, height: 824),
                      cornerWidth: 186, cornerHeight: 186, transform: nil)
    ctx.saveGState()
    ctx.setShadow(offset: CGSize(width: 0, height: -12*s), blur: 24*s,
                  color: CGColor(gray: 0, alpha: 0.32))
    ctx.addPath(tile)
    ctx.fillPath()
    ctx.restoreGState()
    ctx.addPath(tile)
    ctx.clip()
    gradient(CGColor(red: 0.15, green: 0.37, blue: 0.33, alpha: 1),
             CGColor(red: 0.04, green: 0.17, blue: 0.16, alpha: 1), from: 100, to: 920)
    ctx.setLineCap(.round)
    ctx.setLineJoin(.round)
    ctx.setLineWidth(pixels < 64 ? 58 : 46)
    ctx.setStrokeColor(CGColor(red: 1, green: 0.88, blue: 0.68, alpha: 1))
    ctx.addLines(between: [CGPoint(x: 249,y: 732),CGPoint(x: 249,y: 463),CGPoint(x: 512,y: 243),
                           CGPoint(x: 775,y: 463),CGPoint(x: 775,y: 732)])
    ctx.strokePath()
    ctx.move(to: CGPoint(x: 516,y: 388))
    ctx.addCurve(to: CGPoint(x: 360,y: 665), control1: CGPoint(x: 532,y: 522), control2: CGPoint(x: 360,y: 537))
    ctx.addCurve(to: CGPoint(x: 664,y: 652), control1: CGPoint(x: 360,y: 863), control2: CGPoint(x: 664,y: 860))
    ctx.addCurve(to: CGPoint(x: 610,y: 533), control1: CGPoint(x: 664,y: 596), control2: CGPoint(x: 637,y: 558))
    ctx.addQuadCurve(to: CGPoint(x: 598,y: 617), control: CGPoint(x: 615,y: 582))
    ctx.addCurve(to: CGPoint(x: 516,y: 388), control1: CGPoint(x: 608,y: 505), control2: CGPoint(x: 561,y: 427))
    ctx.closePath()
    ctx.clip()
    gradient(CGColor(red: 1, green: 0.87, blue: 0.56, alpha: 1),
             CGColor(red: 1, green: 0.47, blue: 0.21, alpha: 1), from: 420, to: 780)
    ctx.move(to: CGPoint(x: 514,y: 586))
    ctx.addCurve(to: CGPoint(x: 450,y: 733), control1: CGPoint(x: 517,y: 650), control2: CGPoint(x: 450,y: 673))
    ctx.addCurve(to: CGPoint(x: 574,y: 735), control1: CGPoint(x: 450,y: 833), control2: CGPoint(x: 574,y: 829))
    ctx.addQuadCurve(to: CGPoint(x: 514,y: 586), control: CGPoint(x: 575,y: 662))
    ctx.setFillColor(CGColor(red: 1, green: 0.94, blue: 0.71, alpha: 1))
    ctx.fillPath()
    let image = NSBitmapImageRep(cgImage: ctx.makeImage()!)
    try image.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: path))
}
for points in [16, 32, 128, 256, 512] {
    let base = CommandLine.arguments[1] + "/icon_\(points)x\(points)"
    try draw(points, base + ".png")
    try draw(points * 2, base + "@2x.png")
}
