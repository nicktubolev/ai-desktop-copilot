import AppKit
for path in CommandLine.arguments.dropFirst() {
    let rep = NSBitmapImageRep(data: try! Data(contentsOf: URL(fileURLWithPath: path)))!
    var hits = 0
    for y in stride(from: 0, to: rep.pixelsHigh, by: 2) {
        for x in stride(from: 0, to: rep.pixelsWide, by: 2) {
            if let c = rep.colorAt(x: x, y: y)?.usingColorSpace(.sRGB),
               c.redComponent > 0.8, c.greenComponent < 0.35, c.blueComponent > 0.8 { hits += 1 }
        }
    }
    print(path, "magentaSamples=\(hits)")
}
