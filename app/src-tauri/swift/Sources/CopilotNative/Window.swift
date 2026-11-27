import AppKit
import SwiftRs

/// Pins the window above other apps and on every Space, or restores a normal window.
/// `address` is the NSWindow pointer; the caller runs this on the main thread.
/// The activation policy is never switched here: each switch can leave a duplicate Dock icon.
@_cdecl("set_window_pinned")
public func setWindowPinned(address: Int, pinned: Bool) {
    guard let pointer = UnsafeMutableRawPointer(bitPattern: address) else { return }
    let window = Unmanaged<NSWindow>.fromOpaque(pointer).takeUnretainedValue()
    let overlay: NSWindow.CollectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
    window.hidesOnDeactivate = false
    if pinned {
        window.level = .floating
        window.collectionBehavior.remove(.moveToActiveSpace)
        window.collectionBehavior.formUnion(overlay)
    } else {
        window.level = .normal
        window.collectionBehavior.subtract(overlay)
    }
}
