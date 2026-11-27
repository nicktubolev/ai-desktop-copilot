import AppKit
import SwiftRs

/// Pins the window above other apps, on every Space and beside full-screen apps, or restores a normal window.
/// `address` is the NSWindow pointer; the caller runs this on the main thread.
/// `keepDockIcon` is false in menu-bar-only mode, where the app stays an accessory app.
/// Whether the window is already pinned; settings are re-applied on every save and the policy switch must not repeat.
private var isPinned = false

@_cdecl("set_window_pinned")
public func setWindowPinned(address: Int, pinned: Bool, keepDockIcon: Bool) {
    guard let pointer = UnsafeMutableRawPointer(bitPattern: address) else { return }
    let window = Unmanaged<NSWindow>.fromOpaque(pointer).takeUnretainedValue()
    let overlay: NSWindow.CollectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
    let newlyPinned = pinned && !isPinned
    isPinned = pinned
    window.hidesOnDeactivate = false
    if !pinned {
        window.level = .normal
        window.collectionBehavior.subtract(overlay)
        return
    }
    window.level = .floating
    window.collectionBehavior.remove(.moveToActiveSpace)
    window.collectionBehavior.formUnion(overlay)
    // macOS admits a regular app's window into full-screen Spaces only after the app has been an accessory
    // (UI element) app. Switching the Dock icon off and on quickly makes macOS leave duplicate Dock icons, so
    // this happens once per pinning, and the icon returns only after a full second.
    guard newlyPinned else { return }
    NSApp.setActivationPolicy(.accessory)
    DispatchQueue.main.asyncAfter(deadline: .now() + 1.0) {
        if keepDockIcon { NSApp.setActivationPolicy(.regular) }
        window.orderFrontRegardless()
    }
}
