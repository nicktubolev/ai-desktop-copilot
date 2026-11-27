import AVFoundation
import CoreAudio
import SwiftRs

/// One recording at a time. Raw audio is written in the source format, then converted to 16 kHz mono on stop.
private final class Recorder {
    static let shared = Recorder()

    private let lock = NSLock()
    private var file: AVAudioFile?
    private var rawURL: URL?
    private var peak: Float = 0
    private var level: Float = 0
    private var frames: AVAudioFramePosition = 0
    private var sampleRate: Double = 0
    private var stopSource: (() -> Void)?

    var isRecording: Bool { lock.withLock { stopSource != nil } }

    func write(_ buffer: AVAudioPCMBuffer) {
        lock.withLock {
            var bufferPeak: Float = 0
            if let channel = buffer.floatChannelData?[0] {
                for i in 0..<Int(buffer.frameLength) { bufferPeak = max(bufferPeak, abs(channel[i])) }
            }
            peak = max(peak, bufferPeak)
            level = bufferPeak
            frames += AVAudioFramePosition(buffer.frameLength)
            try? file?.write(from: buffer)
        }
    }

    func begin(format: AVAudioFormat, rawURL: URL, stop: @escaping () -> Void) throws {
        let file = try AVAudioFile(forWriting: rawURL, settings: format.settings, commonFormat: .pcmFormatFloat32, interleaved: format.isInterleaved)
        lock.withLock {
            self.file = file
            self.rawURL = rawURL
            self.peak = 0
            self.level = 0
            self.frames = 0
            self.sampleRate = format.sampleRate
            self.stopSource = stop
        }
    }

    /// Stops the source and returns the raw file with its stats, or nil when nothing was recording.
    func end() -> (url: URL, seconds: Double, peak: Float)? {
        let stop = lock.withLock { () -> (() -> Void)? in
            defer { stopSource = nil }
            return stopSource
        }
        guard let stop else { return nil }
        stop()
        return lock.withLock {
            defer { file = nil; rawURL = nil }
            guard let rawURL else { return nil }
            return (rawURL, sampleRate > 0 ? Double(frames) / sampleRate : 0, peak)
        }
    }

    var status: (seconds: Double, level: Float) {
        lock.withLock { (sampleRate > 0 ? Double(frames) / sampleRate : 0, level) }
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

private func startSystemAudio(rawURL: URL) -> [String: Any] {
    let description = CATapDescription(stereoGlobalTapButExcludeProcesses: ownProcessObject().map { [$0] } ?? [])
    description.uuid = UUID()
    description.isPrivate = true
    description.muteBehavior = .unmuted

    var tapID = AudioObjectID(kAudioObjectUnknown)
    guard AudioHardwareCreateProcessTap(description, &tapID) == noErr else { return ["ok": false, "error": "systemAudioUnavailable"] }

    var formatAddress = AudioObjectPropertyAddress(
        mSelector: kAudioTapPropertyFormat, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    var asbd = AudioStreamBasicDescription()
    var size = UInt32(MemoryLayout<AudioStreamBasicDescription>.size)
    guard AudioObjectGetPropertyData(tapID, &formatAddress, 0, nil, &size, &asbd) == noErr,
          let format = AVAudioFormat(streamDescription: &asbd) else {
        AudioHardwareDestroyProcessTap(tapID)
        return ["ok": false, "error": "systemAudioUnavailable"]
    }

    let aggregate: [String: Any] = [
        kAudioAggregateDeviceNameKey: "AI Desktop Copilot System Audio",
        kAudioAggregateDeviceUIDKey: UUID().uuidString,
        kAudioAggregateDeviceIsPrivateKey: true,
        kAudioAggregateDeviceIsStackedKey: false,
        kAudioAggregateDeviceTapAutoStartKey: true,
        kAudioAggregateDeviceTapListKey: [[kAudioSubTapUIDKey: description.uuid.uuidString, kAudioSubTapDriftCompensationKey: true]],
    ]
    var deviceID = AudioObjectID(kAudioObjectUnknown)
    guard AudioHardwareCreateAggregateDevice(aggregate as CFDictionary, &deviceID) == noErr else {
        AudioHardwareDestroyProcessTap(tapID)
        return ["ok": false, "error": "systemAudioUnavailable"]
    }

    var procID: AudioDeviceIOProcID?
    let queue = DispatchQueue(label: "copilot.system-audio")
    let created = AudioDeviceCreateIOProcIDWithBlock(&procID, deviceID, queue) { _, input, _, _, _ in
        guard let buffer = AVAudioPCMBuffer(pcmFormat: format, bufferListNoCopy: input, deallocator: nil) else { return }
        Recorder.shared.write(buffer)
    }
    guard created == noErr, let procID else {
        AudioHardwareDestroyAggregateDevice(deviceID)
        AudioHardwareDestroyProcessTap(tapID)
        return ["ok": false, "error": "systemAudioUnavailable"]
    }
    do {
        try Recorder.shared.begin(format: format, rawURL: rawURL) {
            AudioDeviceStop(deviceID, procID)
            AudioDeviceDestroyIOProcID(deviceID, procID)
            AudioHardwareDestroyAggregateDevice(deviceID)
            AudioHardwareDestroyProcessTap(tapID)
            queue.sync {}
        }
    } catch {
        AudioDeviceDestroyIOProcID(deviceID, procID)
        AudioHardwareDestroyAggregateDevice(deviceID)
        AudioHardwareDestroyProcessTap(tapID)
        return ["ok": false, "error": "writeFailed"]
    }
    guard AudioDeviceStart(deviceID, procID) == noErr else {
        _ = Recorder.shared.end()
        return ["ok": false, "error": "systemAudioUnavailable"]
    }
    return ["ok": true]
}

private func startMicrophone(rawURL: URL) -> [String: Any] {
    let granted = blocking { await AVCaptureDevice.requestAccess(for: .audio) }
    guard granted else { return ["ok": false, "error": "microphonePermissionDenied"] }
    let engine = AVAudioEngine()
    let input = engine.inputNode
    let format = input.outputFormat(forBus: 0)
    guard format.sampleRate > 0 else { return ["ok": false, "error": "noMicrophone"] }
    do {
        try Recorder.shared.begin(format: format, rawURL: rawURL) {
            input.removeTap(onBus: 0)
            engine.stop()
        }
        input.installTap(onBus: 0, bufferSize: 4096, format: format) { buffer, _ in Recorder.shared.write(buffer) }
        try engine.start()
        return ["ok": true]
    } catch {
        _ = Recorder.shared.end()
        return ["ok": false, "error": "noMicrophone"]
    }
}

/// `source`: 0 = system audio, 1 = microphone. Raw audio goes to `rawPath`.
@_cdecl("audio_start")
public func audioStart(source: Int, rawPath: SRString) -> SRString {
    guard !Recorder.shared.isRecording else { return json(["ok": false, "error": "alreadyRecording"]) }
    let url = URL(fileURLWithPath: rawPath.toString())
    return json(source == 0 ? startSystemAudio(rawURL: url) : startMicrophone(rawURL: url))
}

@_cdecl("audio_status")
public func audioStatus() -> SRString {
    let status = Recorder.shared.status
    return json(["recording": Recorder.shared.isRecording, "seconds": status.seconds, "level": status.level])
}

/// Stops recording and writes 16 kHz mono 16-bit PCM WAV to `wavPath`; the raw file is deleted.
@_cdecl("audio_stop")
public func audioStop(wavPath: SRString) -> SRString {
    guard let recorded = Recorder.shared.end() else { return json(["ok": false, "error": "notRecording"]) }
    defer { try? FileManager.default.removeItem(at: recorded.url) }
    do {
        try convertToWhisperFormat(from: recorded.url, to: URL(fileURLWithPath: wavPath.toString()))
        return json(["ok": true, "seconds": recorded.seconds, "peak": recorded.peak])
    } catch {
        return json(["ok": false, "error": "conversionFailed", "detail": String(describing: error)])
    }
}

/// Stops recording and deletes everything it wrote.
@_cdecl("audio_discard")
public func audioDiscard() {
    if let recorded = Recorder.shared.end() { try? FileManager.default.removeItem(at: recorded.url) }
}

private func convertToWhisperFormat(from source: URL, to destination: URL) throws {
    let input = try AVAudioFile(forReading: source)
    guard let target = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 16_000, channels: 1, interleaved: true),
          let converter = AVAudioConverter(from: input.processingFormat, to: target) else {
        throw NSError(domain: "CopilotNative", code: 1)
    }
    let output = try AVAudioFile(forWriting: destination, settings: target.settings, commonFormat: .pcmFormatInt16, interleaved: true)
    let chunk: AVAudioFrameCount = 8192
    var finished = false
    while !finished {
        guard let outBuffer = AVAudioPCMBuffer(pcmFormat: target, frameCapacity: chunk) else { break }
        var conversionError: NSError?
        let status = converter.convert(to: outBuffer, error: &conversionError) { _, inputStatus in
            guard let inBuffer = AVAudioPCMBuffer(pcmFormat: input.processingFormat, frameCapacity: chunk),
                  (try? input.read(into: inBuffer)) != nil, inBuffer.frameLength > 0 else {
                inputStatus.pointee = .endOfStream
                return nil
            }
            inputStatus.pointee = .haveData
            return inBuffer
        }
        if let conversionError { throw conversionError }
        if outBuffer.frameLength > 0 { try output.write(from: outBuffer) }
        finished = status == .endOfStream || status == .error
    }
}
