import Foundation
import Observation

/// Talking to Claude, for the screen: the conversation, what's being typed or said, and the
/// answers given.
@MainActor @Observable final class Claude {
    /// An answer that may get a reason.
    struct Judged {
        var id: UUID
        var title: String
        var verdict: Verdict
    }
    enum ButtonRole { case talk, finish, send, stop }

    private(set) var talk: Conversation
    var draft = ""
    private(set) var judged: Judged?
    let speech = SpeechInput()
    /// Something about this phone, rather than the conversation.
    private(set) var problem = ""

    @ObservationIgnored var send: (Message) -> Void = { _ in }
    @ObservationIgnored private let answers = AnswerLog()
    @ObservationIgnored private let defaults = UserDefaults.standard

    init() {
        let place = defaults.data(forKey: "chat").flatMap { try? JSONDecoder().decode(Conversation.Place.self, from: $0) }
        talk = Conversation(place: place)
        talk.mode = defaults.string(forKey: "mode").flatMap(Conversation.Mode.init) ?? .ask
        speech.onEnd = { [weak self] text in self?.heard(text) }
        speech.onProblem = { [weak self] text in self?.problem = text }
    }

    var mode: Conversation.Mode {
        get { talk.mode }
        set {
            talk.mode = newValue
            defaults.set(newValue.rawValue, forKey: "mode")
        }
    }

    var notice: String { problem.isEmpty ? talk.notice : problem }

    /// What the one button does now. Typing only counts where there's a bar to type in.
    func role(typing: Bool) -> ButtonRole {
        if speech.active { return .finish }
        if typing, !draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return .send }
        return talk.working || talk.ask != nil ? .stop : .talk
    }

    func press(typing: Bool) {
        problem = ""
        switch role(typing: typing) {
        case .finish: speech.finish()
        case .send: submit(draft)
        case .stop: act { $0.stop() }
        case .talk: if talk.ready { speech.start() }
        }
    }

    func submit(_ text: String) {
        let text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        // Not connected: it stays where it was written.
        guard !text.isEmpty else { return }
        guard talk.ready else {
            draft = text
            return
        }
        draft = ""
        problem = ""
        if let judged {
            answers.why(judged.id, text)
            self.judged = nil
            let word = judged.verdict == .no ? "no" : "that I wasn’t sure"
            act { $0.say("Why I said \(word) to “\(judged.title)”: \(text)") }
        } else {
            act { $0.say(text) }
        }
    }

    /// `why`: ask for a reason after a no or an unclear.
    func answer(_ verdict: Verdict, why: Bool) {
        guard let ask = talk.ask, talk.ready else { return }
        let id = answers.add(ask, verdict)
        act { $0.answer(verdict) }
        judged = why && verdict != .yes && !ask.help && ask.questions.isEmpty ? Judged(id: id, title: ask.title, verdict: verdict) : nil
    }

    func choose(_ choice: String) { act { $0.choose(choice) } }
    func resume() { act { $0.resume() } }
    func skipWhy() { judged = nil }

    func hear(_ data: Data) {
        guard let messages = try? JSONSerialization.jsonObject(with: data) as? [Message] else { return }
        let asking = talk.ask
        for message in messages { act { $0.hear(message) } }
        // A question takes the bar: words half said wait in it.
        if let ask = talk.ask, ask != asking {
            judged = nil
            if speech.active {
                draft = speech.text
                speech.cancel()
            }
        }
    }

    /// The connection is gone, or going.
    func pause() {
        if speech.active { draft = speech.text }
        speech.cancel()
        act { $0.lost() }
    }

    private func heard(_ text: String) {
        if !text.isEmpty { submit(text) }
    }

    private func act(_ change: (inout Conversation) -> [Message]) {
        let before = talk.place
        let out = change(&talk)
        if talk.place != before { defaults.set(try? JSONEncoder().encode(talk.place), forKey: "chat") }
        out.forEach(send)
    }
}

/// What was asked and how it was answered, for later: one JSON object a line, in the app's
/// private folder on this phone.
private struct AnswerLog {
    private let file = URL.applicationSupportDirectory.appending(path: "answers.jsonl")

    func add(_ ask: Ask, _ verdict: Verdict) -> UUID {
        let id = UUID()
        write(["id": id.uuidString, "at": Date.now.ISO8601Format(), "title": ask.title, "detail": ask.detail, "answer": verdict.rawValue])
        return id
    }

    /// The reason for an answer, once there is one.
    func why(_ id: UUID, _ text: String) { write(["id": id.uuidString, "why": text]) }

    private func write(_ line: [String: String]) {
        guard var data = try? JSONEncoder().encode(line) else { return }
        data.append(0x0A)
        if let handle = try? FileHandle(forWritingTo: file) {
            defer { try? handle.close() }
            _ = try? handle.seekToEnd()
            try? handle.write(contentsOf: data)
        } else {
            try? data.write(to: file, options: .completeFileProtection)
        }
    }
}
