import AVFoundation
import Observation
import Speech

/// Turns what's said into text, on this phone (Apple's SpeechAnalyzer). It ends on
/// `finish()`, or by itself after a pause.
@MainActor @Observable final class SpeechInput {
    /// Quiet this long after some words: done talking.
    private static let pause = Duration.seconds(1.8)
    /// Not a word for this long: nobody's talking.
    private static let silence = Duration.seconds(8)

    /// From the tap until the words are handed over.
    private(set) var active = false
    /// The microphone is on.
    private(set) var hearing = false
    private(set) var text = ""

    /// The words, or nothing if there weren't any.
    @ObservationIgnored var onEnd: (String) -> Void = { _ in }
    @ObservationIgnored var onProblem: (String) -> Void = { _ in }
    @ObservationIgnored private var microphone: Microphone?
    @ObservationIgnored private var quiet: Task<Void, Never>?
    /// Counts tries, to tell the current one from one that was called off.
    @ObservationIgnored private var turn = 0

    func start() {
        guard !active else { return }
        (active, hearing, text) = (true, false, "")
        turn += 1
        let mine = turn
        Task {
            do {
                try await listen(mine)
            } catch {
                guard turn == mine else { return }
                cancel()
                onProblem((error as? SpeechProblem)?.said ?? "Voice isn’t working right now: \(error.localizedDescription)")
            }
        }
    }

    /// Done talking: the last words are still worked out, then `onEnd` gets them all.
    func finish() {
        guard active else { return }
        quiet?.cancel()
        // Not even listening yet.
        guard let microphone else {
            cancel()
            return
        }
        hearing = false
        microphone.stop()
    }

    func cancel() {
        turn += 1
        quiet?.cancel()
        microphone?.stop()
        microphone = nil
        (active, hearing, text) = (false, false, "")
    }

    private func listen(_ mine: Int) async throws {
        guard await AVAudioApplication.requestRecordPermission() else {
            throw SpeechProblem("Allow the microphone for this app in Settings to talk to Claude.")
        }
        let engine = try await Recognizer.make()
        if let request = try await AssetInventory.assetInstallationRequest(supporting: [engine.module]) {
            try await request.downloadAndInstall()
        }
        let analyzer = SpeechAnalyzer(modules: [engine.module])
        guard let format = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [engine.module]) else {
            throw SpeechProblem("This iPhone can’t turn speech into text.")
        }
        try await analyzer.prepareToAnalyze(in: format)
        guard turn == mine else { return }

        let microphone = Microphone()
        let sound = try microphone.start(as: format)
        self.microphone = microphone
        hearing = true
        wait(Self.silence)
        try await analyzer.start(inputSequence: sound)
        // Once the sound ends, so do the results.
        let ending = Task { try await microphone.ended(); try await analyzer.finalizeAndFinishThroughEndOfInput() }
        defer { ending.cancel() }

        var settled = ""
        do {
            for try await (words, final) in engine.results() {
                guard turn == mine else { break }
                if final { settled += words }
                text = final ? settled : settled + words
                if hearing, !text.isEmpty { wait(Self.pause) }
            }
        } catch {
            microphone.stop()
            throw error
        }
        guard turn == mine else {
            await analyzer.cancelAndFinishNow()
            return
        }
        let said = text.trimmingCharacters(in: .whitespacesAndNewlines)
        cancel()
        onEnd(said)
    }

    private func wait(_ time: Duration) {
        quiet?.cancel()
        quiet = Task { [weak self] in
            try? await Task.sleep(for: time)
            if !Task.isCancelled { self?.finish() }
        }
    }
}

struct SpeechProblem: Error {
    let said: String
    init(_ said: String) { self.said = said }
}

/// Apple's newer speech model where the phone has it, else the one dictation uses.
private enum Recognizer {
    case new(SpeechTranscriber)
    case dictation(DictationTranscriber)

    static func make() async throws -> Recognizer {
        if SpeechTranscriber.isAvailable, let locale = await SpeechTranscriber.supportedLocale(equivalentTo: .current) {
            return .new(SpeechTranscriber(locale: locale, transcriptionOptions: [], reportingOptions: [.volatileResults], attributeOptions: []))
        }
        guard let locale = await DictationTranscriber.supportedLocale(equivalentTo: .current) else {
            throw SpeechProblem("This iPhone can’t turn speech into text in your language.")
        }
        return .dictation(DictationTranscriber(locale: locale, preset: .progressiveLongDictation))
    }

    var module: any SpeechModule {
        switch self {
        case .new(let t): t
        case .dictation(let t): t
        }
    }

    /// The words as they're worked out, and whether they're settled.
    func results() -> AsyncThrowingStream<(String, Bool), Error> {
        AsyncThrowingStream { out in
            let task = Task {
                do {
                    switch self {
                    case .new(let t): for try await r in t.results { out.yield((String(r.text.characters), r.isFinal)) }
                    case .dictation(let t): for try await r in t.results { out.yield((String(r.text.characters), r.isFinal)) }
                    }
                    out.finish()
                } catch {
                    out.finish(throwing: error)
                }
            }
            out.onTermination = { _ in task.cancel() }
        }
    }
}

/// The microphone's sound, in the format the recognizer takes. Its callback runs on an audio
/// thread, so none of this belongs to the main one.
private final class Microphone: @unchecked Sendable {
    private let engine = AVAudioEngine()
    private let lock = NSLock()
    private var out: AsyncStream<AnalyzerInput>.Continuation?
    private let (over, overOut) = AsyncStream.makeStream(of: Void.self)

    func start(as format: AVAudioFormat) throws -> AsyncStream<AnalyzerInput> {
        let session = AVAudioSession.sharedInstance()
        try session.setCategory(.record, mode: .measurement, options: .duckOthers)
        try session.setActive(true, options: .notifyOthersOnDeactivation)
        let input = engine.inputNode
        let natural = input.outputFormat(forBus: 0)
        guard natural.sampleRate > 0, let converter = AVAudioConverter(from: natural, to: format) else {
            throw SpeechProblem("The microphone isn’t available right now.")
        }
        // Nothing made up at the start of each piece.
        converter.primeMethod = .none
        let (stream, out) = AsyncStream.makeStream(of: AnalyzerInput.self)
        self.out = out
        input.installTap(onBus: 0, bufferSize: 4096, format: natural) { buffer, _ in
            if let piece = Self.convert(buffer, converter, format) { out.yield(AnalyzerInput(buffer: piece)) }
        }
        engine.prepare()
        do {
            try engine.start()
        } catch {
            stop()
            throw error
        }
        return stream
    }

    func stop() {
        let out = lock.withLock {
            defer { self.out = nil }
            return self.out
        }
        guard let out else { return }
        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
        out.finish()
        overOut.finish()
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    /// Waits for `stop()`.
    func ended() async throws {
        for await _ in over {}
        try Task.checkCancellation()
    }

    private static func convert(_ buffer: AVAudioPCMBuffer, _ converter: AVAudioConverter, _ format: AVAudioFormat) -> AVAudioPCMBuffer? {
        let room = AVAudioFrameCount((Double(buffer.frameLength) * format.sampleRate / buffer.format.sampleRate).rounded(.up)) + 1
        guard let piece = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: room) else { return nil }
        var given = false
        var error: NSError?
        converter.convert(to: piece, error: &error) { _, status in
            status.pointee = given ? .noDataNow : .haveData
            defer { given = true }
            return given ? nil : buffer
        }
        return error == nil && piece.frameLength > 0 ? piece : nil
    }
}
