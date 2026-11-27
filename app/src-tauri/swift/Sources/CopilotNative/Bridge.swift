import Foundation
import SwiftRs

func json(_ value: [String: Any]) -> SRString {
    let data = (try? JSONSerialization.data(withJSONObject: value, options: [.sortedKeys])) ?? Data("{}".utf8)
    return SRString(String(decoding: data, as: UTF8.self))
}

/// Bridges async work to a synchronous C entry point. Callers are Rust worker threads, never the main thread.
func blocking<T>(_ work: @escaping () async -> T) -> T {
    let semaphore = DispatchSemaphore(value: 0)
    var result: T?
    Task.detached {
        result = await work()
        semaphore.signal()
    }
    semaphore.wait()
    return result!
}

