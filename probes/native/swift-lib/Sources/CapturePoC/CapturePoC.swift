// Phase 0.4 throwaway probe: screenshot, system audio tap, microphone, permission state.
import AppKit
import AVFoundation
import CoreAudio
import ScreenCaptureKit
import SwiftRs
import UniformTypeIdentifiers

private func json(_ value: [String: Any]) -> SRString {
    let data = (try? JSONSerialization.data(withJSONObject: value, options: [.sortedKeys])) ?? Data("{}".utf8)
    return SRString(String(decoding: data, as: UTF8.self))
}

/// Runs async work from a synchronous C entry point; callers are Rust worker threads, never the main thread.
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

@_cdecl("permission_status")
public func permissionStatus() -> SRString {
    let mic: String
    switch AVCaptureDevice.authorizationStatus(for: .audio) {
    case .authorized: mic = "authorized"
    case .denied: mic = "denied"
    case .restricted: mic = "restricted"
    case .notDetermined: mic = "notDetermined"
    @unknown default: mic = "unknown"
    }
    return json(["screenPreflight": CGPreflightScreenCaptureAccess(), "microphone": mic, "pid": getpid()])
}

@_cdecl("request_screen_access")
public func requestScreenAccess() -> Bool {
    CGRequestScreenCaptureAccess()
}

@_cdecl("capture_display")
public func captureDisplay(path: SRString, excludeSelf: Bool) -> SRString {
    blocking {
        let started = Date()
        do {
            let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
            let mouse = NSEvent.mouseLocation
            let screen = NSScreen.screens.first { NSMouseInRect(mouse, $0.frame, false) } ?? NSScreen.main
            let screenID = (screen?.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.uint32Value
            guard let display = content.displays.first(where: { $0.displayID == screenID }) ?? content.displays.first else {
                return json(["ok": false, "error": "noDisplay"])
            }
            let own = excludeSelf ? content.applications.filter { $0.processID == getpid() } : []
            let filter = SCContentFilter(display: display, excludingApplications: own, exceptingWindows: [])
            let config = SCStreamConfiguration()
            config.width = Int(filter.contentRect.width * CGFloat(filter.pointPixelScale))
            config.height = Int(filter.contentRect.height * CGFloat(filter.pointPixelScale))
            config.showsCursor = false
            let image = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: config)
            let url = URL(fileURLWithPath: path.toString())
            guard let dest = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil) else {
                return json(["ok": false, "error": "pngDestination"])
            }
            CGImageDestinationAddImage(dest, image, nil)
            CGImageDestinationFinalize(dest)
            return json([
                "ok": true, "width": image.width, "height": image.height,
                "displays": content.displays.count, "displayID": display.displayID,
                "excludedApps": own.count, "ms": Int(Date().timeIntervalSince(started) * 1000),
            ])
        } catch {
            return json(["ok": false, "error": String(describing: error)])
        }
    }
}

private func ownProcessObject() -> AudioObjectID? {
    var pid = getpid()
    var address = AudioObjectPropertyAddress(
        mSelector: kAudioHardwarePropertyTranslatePIDToProcessObject,
        mScope: kAudioObjectPropertyScopeGlobal,
        mElement: kAudioObjectPropertyElementMain)
    var object = AudioObjectID(kAudioObjectUnknown)
    var size = UInt32(MemoryLayout<AudioObjectID>.size)
    let status = AudioObjectGetPropertyData(
        AudioObjectID(kAudioObjectSystemObject), &address, UInt32(MemoryLayout<pid_t>.size), &pid, &size, &object)
    return status == noErr && object != kAudioObjectUnknown ? object : nil
}

@_cdecl("record_system_audio")
public func recordSystemAudio(path: SRString, seconds: Int) -> SRString {
    let description = CATapDescription(stereoGlobalTapButExcludeProcesses: ownProcessObject().map { [$0] } ?? [])
    description.uuid = UUID()
    description.isPrivate = true
    description.muteBehavior = .unmuted

    var tapID = AudioObjectID(kAudioObjectUnknown)
    var status = AudioHardwareCreateProcessTap(description, &tapID)
    guard status == noErr else { return json(["ok": false, "stage": "createTap", "status": status]) }
    defer { AudioHardwareDestroyProcessTap(tapID) }

    var formatAddress = AudioObjectPropertyAddress(
        mSelector: kAudioTapPropertyFormat, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    var asbd = AudioStreamBasicDescription()
    var size = UInt32(MemoryLayout<AudioStreamBasicDescription>.size)
    status = AudioObjectGetPropertyData(tapID, &formatAddress, 0, nil, &size, &asbd)
    guard status == noErr, let format = AVAudioFormat(streamDescription: &asbd) else {
        return json(["ok": false, "stage": "tapFormat", "status": status])
    }

    let aggregate: [String: Any] = [
        kAudioAggregateDeviceNameKey: "CopilotProbeTap",
        kAudioAggregateDeviceUIDKey: UUID().uuidString,
        kAudioAggregateDeviceIsPrivateKey: true,
        kAudioAggregateDeviceIsStackedKey: false,
        kAudioAggregateDeviceTapAutoStartKey: true,
        kAudioAggregateDeviceTapListKey: [[kAudioSubTapUIDKey: description.uuid.uuidString, kAudioSubTapDriftCompensationKey: true]],
    ]
    var deviceID = AudioObjectID(kAudioObjectUnknown)
    status = AudioHardwareCreateAggregateDevice(aggregate as CFDictionary, &deviceID)
    guard status == noErr else { return json(["ok": false, "stage": "aggregate", "status": status]) }
    defer { AudioHardwareDestroyAggregateDevice(deviceID) }

    let file: AVAudioFile
    do {
        file = try AVAudioFile(
            forWriting: URL(fileURLWithPath: path.toString()), settings: format.settings,
            commonFormat: .pcmFormatFloat32, interleaved: format.isInterleaved)
    } catch {
        return json(["ok": false, "stage": "file", "error": String(describing: error)])
    }

    var frames: AVAudioFrameCount = 0
    var peak: Float = 0
    var procID: AudioDeviceIOProcID?
    let queue = DispatchQueue(label: "probe.tap")
    status = AudioDeviceCreateIOProcIDWithBlock(&procID, deviceID, queue) { _, input, _, _, _ in
        guard let buffer = AVAudioPCMBuffer(pcmFormat: format, bufferListNoCopy: input, deallocator: nil) else { return }
        if let channel = buffer.floatChannelData?[0] {
            for i in 0..<Int(buffer.frameLength) { peak = max(peak, abs(channel[i])) }
        }
        frames += buffer.frameLength
        try? file.write(from: buffer)
    }
    guard status == noErr, let procID else { return json(["ok": false, "stage": "ioProc", "status": status]) }
    status = AudioDeviceStart(deviceID, procID)
    guard status == noErr else { return json(["ok": false, "stage": "start", "status": status]) }
    Thread.sleep(forTimeInterval: TimeInterval(seconds))
    AudioDeviceStop(deviceID, procID)
    AudioDeviceDestroyIOProcID(deviceID, procID)
    return queue.sync {
        json(["ok": true, "sampleRate": format.sampleRate, "channels": format.channelCount, "frames": frames, "peak": peak])
    }
}

@_cdecl("record_microphone")
public func recordMicrophone(path: SRString, seconds: Int) -> SRString {
    let granted = blocking { await AVCaptureDevice.requestAccess(for: .audio) }
    guard granted else { return json(["ok": false, "stage": "permission", "error": "denied"]) }
    let engine = AVAudioEngine()
    let input = engine.inputNode
    let format = input.outputFormat(forBus: 0)
    do {
        let file = try AVAudioFile(forWriting: URL(fileURLWithPath: path.toString()), settings: format.settings)
        var frames: AVAudioFrameCount = 0
        input.installTap(onBus: 0, bufferSize: 4096, format: format) { buffer, _ in
            frames += buffer.frameLength
            try? file.write(from: buffer)
        }
        try engine.start()
        Thread.sleep(forTimeInterval: TimeInterval(seconds))
        input.removeTap(onBus: 0)
        engine.stop()
        return json(["ok": true, "sampleRate": format.sampleRate, "channels": format.channelCount, "frames": frames])
    } catch {
        return json(["ok": false, "stage": "engine", "error": String(describing: error)])
    }
}
