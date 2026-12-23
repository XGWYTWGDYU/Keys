// 生成 App 图标与扩展图标：swift scripts/icon.swift
import AppKit
func draw(_ n: Int, _ path: String, rounded: Bool) {
    let c = CGContext(data: nil, width: n, height: n, bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: (rounded ? CGImageAlphaInfo.premultipliedLast : .noneSkipLast).rawValue)!
    let s = CGFloat(n)
    c.translateBy(x: 0, y: s); c.scaleBy(x: 1, y: -1)
    c.setFillColor(CGColor(srgbRed: 1, green: 203/255, blue: 46/255, alpha: 1))
    if rounded { c.addPath(CGPath(roundedRect: .init(x: 0, y: 0, width: s, height: s), cornerWidth: s*0.24, cornerHeight: s*0.24, transform: nil)); c.fillPath() } else { c.fill(.init(x: 0, y: 0, width: s, height: s)) }
    let u = s * (rounded ? 0.74 : 0.62) / 20, x = s/2 - 5*u, y = s/2 - 10*u
    c.setFillColor(CGColor(srgbRed: 11/255, green: 11/255, blue: 12/255, alpha: 1))
    c.addEllipse(in: .init(x: x, y: y, width: 10*u, height: 10*u)); c.addEllipse(in: .init(x: x+3*u, y: y+3*u, width: 4*u, height: 4*u)); c.fillPath(using: .evenOdd)
    for r in [(3.6, 9.6, 2.8, 10.4), (6.3, 13.0, 2.7, 2.2), (6.3, 17.0, 2.7, 2.2)] { c.fill(.init(x: x+r.0*u, y: y+r.1*u, width: r.2*u, height: r.3*u)) }
    try! NSBitmapImageRep(cgImage: c.makeImage()!).representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: path))
}
let set = "app/Resources/Assets.xcassets/AppIcon.appiconset"
draw(1024, "\(set)/icon.png", rounded: false)
for n in [16, 32, 64, 128, 256, 512, 1024] { draw(n, "\(set)/mac\(n).png", rounded: true) }
for n in [16, 32, 48, 128] { draw(n, "extension/icons/\(n).png", rounded: true) }
