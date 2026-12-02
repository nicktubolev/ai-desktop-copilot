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

/// Fades the window's blur material, so a low opacity shows the apps behind instead of a frosted blur.
/// `address` is the NSWindow pointer; the caller runs this on the main thread.
@_cdecl("set_window_material_alpha")
public func setWindowMaterialAlpha(address: Int, alpha: Double) {
    guard let pointer = UnsafeMutableRawPointer(bitPattern: address) else { return }
    let window = Unmanaged<NSWindow>.fromOpaque(pointer).takeUnretainedValue()
    // The blur view is added by the window-effects setup, next to the webview inside the frame view.
    guard let root = window.contentView?.superview ?? window.contentView else { return }
    for view in effectViews(in: root) {
        view.alphaValue = CGFloat(alpha)
    }
}

private func effectViews(in view: NSView) -> [NSVisualEffectView] {
    var found: [NSVisualEffectView] = []
    if let effect = view as? NSVisualEffectView { found.append(effect) }
    for child in view.subviews { found += effectViews(in: child) }
    return found
}
