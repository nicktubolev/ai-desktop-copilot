import AppKit
import ScreenCaptureKit
import SwiftRs
import UniformTypeIdentifiers

private func json(_ value: [String: Any]) -> SRString {
    let data = (try? JSONSerialization.data(withJSONObject: value, options: [.sortedKeys])) ?? Data("{}".utf8)
    return SRString(String(decoding: data, as: UTF8.self))
}

/// Bridges async work to a synchronous C entry point. Callers are Rust worker threads, never the main thread.
private func blocking<T>(_ work: @escaping () async -> T) -> T {
    let semaphore = DispatchSemaphore(value: 0)
    var result: T?
    Task.detached {
        result = await work()
        semaphore.signal()
    }
    semaphore.wait()
    return result!
}

/// Captures the display under the pointer, excluding this app's own windows, as a PNG at `path`.
@_cdecl("capture_display_png")
public func captureDisplayPng(path: SRString) -> SRString {
    if !CGPreflightScreenCaptureAccess() {
        CGRequestScreenCaptureAccess()
        return json(["ok": false, "error": "permissionDenied"])
    }
    return blocking {
        do {
            let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
            let pointer = NSEvent.mouseLocation
            let screen = NSScreen.screens.first { NSMouseInRect(pointer, $0.frame, false) } ?? NSScreen.main
            let screenID = (screen?.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.uint32Value
            guard let display = content.displays.first(where: { $0.displayID == screenID }) ?? content.displays.first else {
                return json(["ok": false, "error": "noDisplay"])
            }
            let ownApp = content.applications.filter { $0.processID == getpid() }
            let filter = SCContentFilter(display: display, excludingApplications: ownApp, exceptingWindows: [])
            let config = SCStreamConfiguration()
            config.width = Int(filter.contentRect.width * CGFloat(filter.pointPixelScale))
            config.height = Int(filter.contentRect.height * CGFloat(filter.pointPixelScale))
            config.showsCursor = false
            let image = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: config)
            let url = URL(fileURLWithPath: path.toString())
            guard let destination = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil) else {
                return json(["ok": false, "error": "writeFailed"])
            }
            CGImageDestinationAddImage(destination, image, nil)
            guard CGImageDestinationFinalize(destination) else { return json(["ok": false, "error": "writeFailed"]) }
            return json(["ok": true, "width": image.width, "height": image.height])
        } catch let error as SCStreamError where error.code == .userDeclined {
            return json(["ok": false, "error": "permissionDenied"])
        } catch {
            return json(["ok": false, "error": "captureFailed", "detail": String(describing: error)])
        }
    }
}
