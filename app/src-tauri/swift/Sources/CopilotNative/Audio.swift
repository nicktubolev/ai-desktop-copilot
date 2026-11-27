import AVFoundation
import CoreAudio
import SwiftRs

/// One recording at a time, made of one track per source. Each track is written raw in its source format,
/// then all tracks are converted to 16 kHz mono and mixed on stop.
private final class Recorder {
    static let shared = Recorder()

    private struct Track {
        let file: AVAudioFile
        let url: URL
        let sampleRate: Double
        var frames: AVAudioFramePosition = 0
        var peak: Float = 0
    }

    private let lock = NSLock()
    private var tracks: [Track] = []
    private var level: Float = 0
    private var stops: [() -> Void] = []

    var isRecording: Bool { lock.withLock { !tracks.isEmpty } }

    /// Starts a new track and returns its index for `write`.
    func addTrack(format: AVAudioFormat, url: URL) throws -> Int {
        let file = try AVAudioFile(forWriting: url, settings: format.settings, commonFormat: .pcmFormatFloat32, interleaved: format.isInterleaved)
        return lock.withLock {
            tracks.append(Track(file: file, url: url, sampleRate: format.sampleRate))
            return tracks.count - 1
        }
    }

    func onStop(_ stop: @escaping () -> Void) {
        lock.withLock { stops.append(stop) }
    }

    func write(_ buffer: AVAudioPCMBuffer, track index: Int) {
        lock.withLock {
            guard tracks.indices.contains(index) else { return }
            var bufferPeak: Float = 0
            if let channel = buffer.floatChannelData?[0] {
                for i in 0..<Int(buffer.frameLength) { bufferPeak = max(bufferPeak, abs(channel[i])) }
            }
            tracks[index].peak = max(tracks[index].peak, bufferPeak)
            tracks[index].frames += AVAudioFramePosition(buffer.frameLength)
            level = max(bufferPeak, level * 0.8)
            try? tracks[index].file.write(from: buffer)
        }
    }

    /// Stops every source and returns the raw files with their stats; empty when nothing was recording.
    func end() -> [(url: URL, seconds: Double, peak: Float)] {
        let stopping = lock.withLock { () -> [() -> Void] in
            defer { stops = [] }
            return stops
        }
        stopping.forEach { $0() }
        return lock.withLock {
            defer { tracks = []; level = 0 }
            return tracks.map { ($0.url, $0.sampleRate > 0 ? Double($0.frames) / $0.sampleRate : 0, $0.peak) }
        }
    }

    var status: (seconds: Double, level: Float) {
        lock.withLock {
            let seconds = tracks.map { $0.sampleRate > 0 ? Double($0.frames) / $0.sampleRate : 0 }.max() ?? 0
            return (seconds, level)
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

/// Adds a system-audio track; returns an error code, or nil once it is running.
private func startSystemAudio(rawURL: URL) -> String? {
    let description = CATapDescription(stereoGlobalTapButExcludeProcesses: ownProcessObject().map { [$0] } ?? [])
    description.uuid = UUID()
    description.isPrivate = true
    description.muteBehavior = .unmuted

    var tapID = AudioObjectID(kAudioObjectUnknown)
    guard AudioHardwareCreateProcessTap(description, &tapID) == noErr else { return "systemAudioUnavailable" }

    var formatAddress = AudioObjectPropertyAddress(
        mSelector: kAudioTapPropertyFormat, mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    var asbd = AudioStreamBasicDescription()
    var size = UInt32(MemoryLayout<AudioStreamBasicDescription>.size)
    guard AudioObjectGetPropertyData(tapID, &formatAddress, 0, nil, &size, &asbd) == noErr,
          let format = AVAudioFormat(streamDescription: &asbd) else {
        AudioHardwareDestroyProcessTap(tapID)
        return "systemAudioUnavailable"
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
        return "systemAudioUnavailable"
    }

    let track: Int
    do {
        track = try Recorder.shared.addTrack(format: format, url: rawURL)
    } catch {
        AudioHardwareDestroyAggregateDevice(deviceID)
        AudioHardwareDestroyProcessTap(tapID)
        return "writeFailed"
    }
    var procID: AudioDeviceIOProcID?
    let queue = DispatchQueue(label: "copilot.system-audio")
    let created = AudioDeviceCreateIOProcIDWithBlock(&procID, deviceID, queue) { _, input, _, _, _ in
        guard let buffer = AVAudioPCMBuffer(pcmFormat: format, bufferListNoCopy: input, deallocator: nil) else { return }
        Recorder.shared.write(buffer, track: track)
    }
    guard created == noErr, let procID else {
        AudioHardwareDestroyAggregateDevice(deviceID)
        AudioHardwareDestroyProcessTap(tapID)
        return "systemAudioUnavailable"
    }
    Recorder.shared.onStop {
        AudioDeviceStop(deviceID, procID)
        AudioDeviceDestroyIOProcID(deviceID, procID)
        AudioHardwareDestroyAggregateDevice(deviceID)
        AudioHardwareDestroyProcessTap(tapID)
        queue.sync {}
    }
    guard AudioDeviceStart(deviceID, procID) == noErr else { return "systemAudioUnavailable" }
    return nil
}

/// Adds a microphone track; returns an error code, or nil once it is running.
private func startMicrophone(rawURL: URL) -> String? {
    let granted = blocking { await AVCaptureDevice.requestAccess(for: .audio) }
    guard granted else { return "microphonePermissionDenied" }
    let engine = AVAudioEngine()
    let input = engine.inputNode
    let format = input.outputFormat(forBus: 0)
    guard format.sampleRate > 0 else { return "noMicrophone" }
    do {
        let track = try Recorder.shared.addTrack(format: format, url: rawURL)
        Recorder.shared.onStop {
            input.removeTap(onBus: 0)
            engine.stop()
        }
        input.installTap(onBus: 0, bufferSize: 4096, format: format) { buffer, _ in Recorder.shared.write(buffer, track: track) }
        try engine.start()
        return nil
    } catch {
        return "noMicrophone"
    }
}

/// `source`: 0 = system audio, 1 = microphone, 2 = both. Raw tracks are written next to `rawPath`.
@_cdecl("audio_start")
public func audioStart(source: Int, rawPath: SRString) -> SRString {
    guard !Recorder.shared.isRecording else { return json(["ok": false, "error": "alreadyRecording"]) }
    let base = rawPath.toString()
    // Microphone first: its permission prompt must finish before system audio starts flowing.
    var starters: [() -> String?] = []
    if source != 0 { starters.append { startMicrophone(rawURL: URL(fileURLWithPath: base + ".mic.caf")) } }
    if source != 1 { starters.append { startSystemAudio(rawURL: URL(fileURLWithPath: base + ".system.caf")) } }
    for start in starters {
        if let error = start() {
            Recorder.shared.end().forEach { try? FileManager.default.removeItem(at: $0.url) }
            return json(["ok": false, "error": error])
        }
    }
    return json(["ok": true])
}

@_cdecl("audio_status")
public func audioStatus() -> SRString {
    let status = Recorder.shared.status
    return json(["recording": Recorder.shared.isRecording, "seconds": status.seconds, "level": status.level])
}

/// Stops recording and writes the tracks, mixed to 16 kHz mono 16-bit PCM WAV, to `wavPath`; raw files are deleted.
@_cdecl("audio_stop")
public func audioStop(wavPath: SRString) -> SRString {
    let recorded = Recorder.shared.end()
    guard !recorded.isEmpty else { return json(["ok": false, "error": "notRecording"]) }
    defer { recorded.forEach { try? FileManager.default.removeItem(at: $0.url) } }
    do {
        let tracks = try recorded.map { try whisperSamples(from: $0.url) }
        try writeWav(mix(tracks), to: URL(fileURLWithPath: wavPath.toString()))
        let seconds = recorded.map(\.seconds).max() ?? 0
        let peak = recorded.map(\.peak).max() ?? 0
        return json(["ok": true, "seconds": seconds, "peak": peak])
    } catch {
        return json(["ok": false, "error": "conversionFailed", "detail": String(describing: error)])
    }
}

/// Stops recording and deletes everything it wrote.
@_cdecl("audio_discard")
public func audioDiscard() {
    Recorder.shared.end().forEach { try? FileManager.default.removeItem(at: $0.url) }
}

private let whisperFormat = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: 16_000, channels: 1, interleaved: false)!

/// Reads a raw track and resamples it to 16 kHz mono.
private func whisperSamples(from source: URL) throws -> [Float] {
    let input = try AVAudioFile(forReading: source)
    guard let converter = AVAudioConverter(from: input.processingFormat, to: whisperFormat) else {
        throw NSError(domain: "CopilotNative", code: 1)
    }
    let chunk: AVAudioFrameCount = 8192
    var samples: [Float] = []
    var finished = false
    while !finished {
        guard let outBuffer = AVAudioPCMBuffer(pcmFormat: whisperFormat, frameCapacity: chunk) else { break }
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
        if let channel = outBuffer.floatChannelData?[0] {
            samples.append(contentsOf: UnsafeBufferPointer(start: channel, count: Int(outBuffer.frameLength)))
        }
        finished = status == .endOfStream || status == .error
    }
    return samples
}

/// Sums tracks that started together, clipping to full scale.
func mix(_ tracks: [[Float]]) -> [Float] {
    guard let length = tracks.map(\.count).max() else { return [] }
    var mixed = [Float](repeating: 0, count: length)
    for track in tracks {
        for (i, sample) in track.enumerated() { mixed[i] += sample }
    }
    return mixed.map { min(1, max(-1, $0)) }
}

private func writeWav(_ samples: [Float], to destination: URL) throws {
    guard let target = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: 16_000, channels: 1, interleaved: true),
          let buffer = AVAudioPCMBuffer(pcmFormat: target, frameCapacity: AVAudioFrameCount(max(samples.count, 1))),
          let channel = buffer.int16ChannelData?[0] else {
        throw NSError(domain: "CopilotNative", code: 2)
    }
    for (i, sample) in samples.enumerated() { channel[i] = Int16(sample * Float(Int16.max)) }
    buffer.frameLength = AVAudioFrameCount(samples.count)
    let output = try AVAudioFile(forWriting: destination, settings: target.settings, commonFormat: .pcmFormatInt16, interleaved: true)
    try output.write(from: buffer)
}
