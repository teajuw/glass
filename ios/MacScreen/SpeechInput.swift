import AVFoundation
import Observation
import Speech

/// Turns what's said into text, on this phone (Apple's SpeechAnalyzer). It ends on
/// `finish()`, or by itself once it's quiet (`Listening`).
@MainActor @Observable final class SpeechInput {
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
        // The end of the last word is still on its way in.
        Task {
            try? await Task.sleep(for: .milliseconds(300))
            microphone.stop()
        }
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
        guard turn == mine else { return }
        // Listening from the start: getting the recognizer ready can take a moment.
        let microphone = Microphone()
        let sound = try microphone.start()
        self.microphone = microphone
        hearing = true
        listenForQuiet(microphone)

        let engine = try await Recognizer.make()
        if let request = try await AssetInventory.assetInstallationRequest(supporting: [engine.module]) {
            try await request.downloadAndInstall()
        }
        let analyzer = SpeechAnalyzer(modules: [engine.module])
        guard let format = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [engine.module], considering: microphone.format) else {
            throw SpeechProblem("This iPhone can’t turn speech into text.")
        }
        try await analyzer.prepareToAnalyze(in: format)
        guard turn == mine else { return }
        try await analyzer.start(inputSequence: try Microphone.convert(sound, from: microphone.format, to: format))
        // Once the sound ends, so do the results.
        let ending = Task { try await microphone.ended(); try await analyzer.finalizeAndFinishThroughEndOfInput() }
        defer { ending.cancel() }

        var settled = ""
        do {
            for try await (words, final) in engine.results() {
                guard turn == mine else { break }
                if final { settled += words }
                text = final ? settled : settled + words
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

    /// Ends it once nobody's talking any more.
    private func listenForQuiet(_ microphone: Microphone) {
        quiet?.cancel()
        quiet = Task { [weak self] in
            var (words, since) = ("", ContinuousClock.now)
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(100))
                guard let self, self.hearing, !Task.isCancelled else { return }
                if self.text != words { (words, since) = (self.text, .now) }
                if Listening.over(words, quiet: microphone.quiet, still: (ContinuousClock.now - since) / .seconds(1)) {
                    self.finish()
                    return
                }
            }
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
        if SpeechTranscriber.isAvailable {
            // The phone's region can be one the model doesn't know, where its languages are known.
            for wanted in [Locale.current] + Locale.preferredLanguages.map(Locale.init(identifier:)) {
                if let locale = await SpeechTranscriber.supportedLocale(equivalentTo: wanted) {
                    // Without `fastResults` words come seconds late, too late to tell an unfinished sentence.
                    return .new(SpeechTranscriber(locale: locale, transcriptionOptions: [], reportingOptions: [.volatileResults, .fastResults], attributeOptions: []))
                }
            }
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

/// The microphone's sound. Its callback runs on an audio thread, so none of this belongs to
/// the main one.
private final class Microphone: @unchecked Sendable {
    private let engine = AVAudioEngine()
    private let lock = NSLock()
    private var out: AsyncStream<AVAudioPCMBuffer>.Continuation?
    private var ear = Ear()
    private let (over, overOut) = AsyncStream.makeStream(of: Void.self)
    private(set) var format = AVAudioFormat()

    /// Seconds since the last sound of talking.
    var quiet: Double { lock.withLock { ear.quiet } }

    /// What it hears, kept until it's read.
    func start() throws -> AsyncStream<AVAudioPCMBuffer> {
        let session = AVAudioSession.sharedInstance()
        // Not `.measurement`: that leaves the voice as faint as it comes in.
        try session.setCategory(.record, mode: .default, options: .duckOthers)
        try session.setActive(true, options: .notifyOthersOnDeactivation)
        let input = engine.inputNode
        let natural = input.outputFormat(forBus: 0)
        guard natural.sampleRate > 0 else { throw SpeechProblem("The microphone isn’t available right now.") }
        format = natural
        let (stream, out) = AsyncStream.makeStream(of: AVAudioPCMBuffer.self)
        self.out = out
        input.installTap(onBus: 0, bufferSize: 4096, format: natural) { [weak self] buffer, _ in
            if let self {
                let loudness = Self.loudness(buffer)
                self.lock.withLock { self.ear.hear(loudness, for: Double(buffer.frameLength) / natural.sampleRate) }
            }
            out.yield(buffer)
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

    /// In decibels: 0 is the loudest there is.
    private static func loudness(_ buffer: AVAudioPCMBuffer) -> Double {
        guard let samples = buffer.floatChannelData?[0], buffer.frameLength > 0 else { return -100 }
        var sum: Float = 0
        for i in 0..<Int(buffer.frameLength) { sum += samples[i * buffer.stride] * samples[i * buffer.stride] }
        return 10 * log10(max(Double(sum) / Double(buffer.frameLength), 1e-10))
    }

    /// The same sound, in the format the recognizer takes.
    static func convert(_ sound: AsyncStream<AVAudioPCMBuffer>, from natural: AVAudioFormat, to format: AVAudioFormat) throws -> AsyncStream<AnalyzerInput> {
        guard let converter = AVAudioConverter(from: natural, to: format) else {
            throw SpeechProblem("The microphone isn’t available right now.")
        }
        // Nothing made up at the start of each piece.
        converter.primeMethod = .none
        let (stream, out) = AsyncStream.makeStream(of: AnalyzerInput.self)
        let task = Task.detached {
            for await buffer in sound {
                if let piece = convert(buffer, converter, format) { out.yield(AnalyzerInput(buffer: piece)) }
            }
            out.finish()
        }
        out.onTermination = { _ in task.cancel() }
        return stream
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
