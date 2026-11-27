import AppKit
import SwiftRs

/// Pins the window above other apps, on every Space and beside full-screen apps, or restores a normal window.
/// `address` is the NSWindow pointer; the caller runs this on the main thread.
/// `keepDockIcon` is false in menu-bar-only mode, where the app stays an accessory app.
@_cdecl("set_window_pinned")
public func setWindowPinned(address: Int, pinned: Bool, keepDockIcon: Bool) {
    guard let pointer = UnsafeMutableRawPointer(bitPattern: address) else { return }
    let window = Unmanaged<NSWindow>.fromOpaque(pointer).takeUnretainedValue()
    let overlay: NSWindow.CollectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
    if pinned {
        window.level = .floating
        window.collectionBehavior.remove(.moveToActiveSpace)
        window.collectionBehavior.formUnion(overlay)
        // macOS admits a regular app's window into full-screen Spaces only after the app has been an accessory
        // (UI element) app; switching there and back keeps the Dock icon while unlocking that.
        NSApp.setActivationPolicy(.accessory)
        DispatchQueue.main.async {
            if keepDockIcon { NSApp.setActivationPolicy(.regular) }
            window.orderFrontRegardless()
        }
    } else {
        window.level = .normal
        window.collectionBehavior.subtract(overlay)
    }
    window.hidesOnDeactivate = false
}
