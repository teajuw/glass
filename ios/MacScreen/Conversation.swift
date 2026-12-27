import Foundation

/// A message to or from the computer, as Glass sends it.
typealias Message = [String: Any]

/// Something Claude wants an answer to.
struct Ask: Equatable {
    enum Source: Equatable {
        /// Claude Code's own question: may it use this tool, or which of these?
        case chat(request: String)
        /// One asked through Glass's tools (`confirm`, `request_help`).
        case agent(id: UInt64)
    }
    struct Question: Equatable {
        var text: String
        var choices: [String]
    }
    var source: Source
    var title: String
    /// What it's about to do, in full.
    var detail = ""
    /// For something only a person can do: yes means it's done.
    var help = false
    /// Claude's own choices, asked one at a time instead of yes or no.
    var questions: [Question] = []
    var answers: [String: String] = [:]

    var question: Question? { questions.first { answers[$0.text] == nil } }
}

enum Verdict: String {
    case yes, no, unclear
}

/// The conversation with Claude on the computer, built from what the computer says. It holds
/// no connection: what comes back from its methods is to be sent.
///
/// The chat belongs to the computer. It goes on while the phone is away, and every new
/// connection asks for its history again.
struct Conversation {
    /// What Claude may do without asking.
    enum Mode: String, CaseIterable {
        case ask = "default"
        case auto
    }
    struct Point: Equatable {
        var display: UInt32
        var x, y: Double
    }
    /// The chat to come back to. Numbers start over when Glass restarts, so the title counts too.
    struct Place: Codable, Equatable {
        var id: UInt64
        var title: String
    }

    var mode = Mode.ask
    private(set) var place: Place?
    /// This connection may talk to Claude.
    private(set) var ready = false
    private(set) var working = false
    private(set) var asks: [Ask] = []
    /// Claude's latest words.
    private(set) var reply = ""
    /// Something went wrong, or needs saying.
    private(set) var notice = ""
    /// Claude's hands are off the screen until the next message.
    private(set) var stopped = false
    /// Paused from Glass, there or in a browser: Claude's next step on the screen waits.
    private(set) var paused = false
    /// Where Claude pointed last, and before that.
    private(set) var points: [Point] = []

    private var chatMode: String?
    /// The last kept event taken in: history and live events overlap.
    private var seen = 0
    private var streaming = false
    /// Events that came while the history was on its way.
    private var waiting: [Message]?
    private var request = 0
    private var listed = false
    /// Going over what happened before, not hearing it now.
    private var replaying = false
    /// This turn was stopped from here: its end isn't news.
    private var halted = false

    /// Added to each message, for quick back and forth.
    static let brief = "[Sent from Glass’s iPhone app. It may be spoken, so a word that makes no sense was probably misheard: go by what was likely meant, or ask. Reply in one or two short, plain sentences, without headings or lists, unless asked for more. Skip narrating routine steps. Always say if something failed, or needs a decision.]"
    static let unsure = "I’m not sure about this one, so don’t do it yet. Tell me in one short sentence what it does and why, then try the same step again in this turn, so that I get the question with its buttons. Don’t ask me in words."

    init(place: Place? = nil) { self.place = place }

    var ask: Ask? { asks.first }

    // MARK: Saying

    mutating func say(_ text: String) -> [Message] {
        let text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard ready, !text.isEmpty else { return [] }
        let full = text.hasPrefix("/") ? text : "\(text)\n\n\(Self.brief)"
        var out: [Message] = stopped ? [["t": "agent", "op": "allow"]] : []
        if let place {
            if let chatMode, chatMode != mode.rawValue {
                out.append(["t": "chats", "op": "configure", "id": place.id, "mode": mode.rawValue])
            }
            out.append(["t": "chats", "op": "send", "id": place.id, "text": full])
        } else {
            request += 1
            out.append(["t": "chats", "op": "start", "provider": "claude", "mode": mode.rawValue, "text": full, "req": request])
        }
        reply = ""
        notice = ""
        points = []
        streaming = false
        halted = false
        working = true
        return out
    }

    /// Ends the turn, and keeps Claude's hands off the screen until the next message.
    mutating func stop() -> [Message] {
        guard ready else { return [] }
        halted = true
        var out: [Message] = [["t": "agent", "op": "stop"]]
        if let place { out.insert(["t": "chats", "op": "interrupt", "id": place.id], at: 0) }
        return out
    }

    /// Lets Claude go on after a pause.
    func resume() -> [Message] { ready ? [["t": "agent", "op": "resume"]] : [] }

    /// Answers the question that's up.
    mutating func answer(_ verdict: Verdict) -> [Message] {
        guard ready, let ask else { return [] }
        asks.removeFirst()
        let yes = verdict == .yes
        switch ask.source {
        case .agent(let id):
            var out: Message = ["t": "agentAnswer", "id": id, "ok": yes]
            if verdict == .unclear { out["note"] = Self.unsure }
            return [out]
        case .chat(let request):
            guard let place else { return [] }
            var out: Message = ["t": "chats", "op": "answer", "id": place.id, "request": request, "allow": yes]
            // To Glass both are a no; this tells them apart in what it keeps.
            if verdict == .unclear { (out["note"], out["unclear"]) = (Self.unsure, true) }
            if yes, !ask.answers.isEmpty { out["answers"] = ask.answers }
            return [out]
        }
    }

    /// Picks one of Claude's own choices. The answers go once every question has one.
    mutating func choose(_ choice: String) -> [Message] {
        guard ready, let question = ask?.question else { return [] }
        asks[0].answers[question.text] = choice
        return asks[0].question == nil ? answer(.yes) : []
    }

    /// The connection is down: nothing can be said until the next `welcome`.
    mutating func lost() -> [Message] {
        ready = false
        return []
    }

    // MARK: Hearing

    mutating func hear(_ message: Message) -> [Message] {
        switch message["t"] as? String {
        case "welcome":
            let features = message["features"] as? Message
            ready = features?["chats"] as? Bool ?? false
            notice = ready ? "" : "Claude can’t be reached here. Connect as this computer’s owner."
            asks = []
            points = []
            working = false
            // Said again on every connection, unless neither.
            stopped = false
            paused = false
            listed = false
            waiting = nil
        case "chats":
            return hearChats(message)
        case "agentStatus":
            let status = message["status"] as? Message
            stopped = status?["stopped"] as? Bool ?? false
            paused = status?["paused"] as? Bool ?? false
        case "agentAction":
            if let display = number(message["display"]), let x = message["x"] as? Double, let y = message["y"] as? Double {
                points = points.suffix(1) + [Point(display: UInt32(truncatingIfNeeded: display), x: x, y: y)]
            }
        case "agentAsk":
            // `consent` is another agent asking to be let in, for the computer's own screen.
            guard let id = number(message["id"]), let kind = message["kind"] as? String, kind != "consent" else { break }
            add(Ask(source: .agent(id: id), title: message["text"] as? String ?? "", help: kind == "help"))
        case "agentAnswered":
            if let id = number(message["id"]) { asks.removeAll { $0.source == .agent(id: id) } }
        case "error":
            notice = message["msg"] as? String ?? "Something went wrong."
            // What was asked for may not have started: the list says.
            if ready { return [["t": "chats", "op": "list"]] }
        default: break
        }
        return []
    }

    private mutating func hearChats(_ message: Message) -> [Message] {
        switch message["op"] as? String {
        case "list":
            return hearList(message["chats"] as? [Message] ?? [])
        case "started":
            guard let id = number(message["id"]), message["req"] as? Int == request else { break }
            place = Place(id: id, title: "")
            return refresh()
        case "history":
            guard let id = number(message["id"]), id == place?.id else { break }
            let late = waiting ?? []
            waiting = nil
            seen = 0
            asks.removeAll { if case .chat = $0.source { true } else { false } }
            let since = (reply, notice)
            (reply, notice) = ("", "")
            replaying = true
            for event in message["events"] as? [Message] ?? [] { take(event) }
            replaying = false
            for event in late { take(event) }
            // Nothing in it yet: keep what was there.
            if reply.isEmpty, seen == 0 { (reply, notice) = since }
        case "event":
            guard let id = number(message["id"]), id == place?.id, let event = message["event"] as? Message else { break }
            if waiting != nil { waiting?.append(event) } else { take(event) }
        case "resync":
            return place == nil ? [] : refresh()
        default: break
        }
        return []
    }

    private mutating func hearList(_ chats: [Message]) -> [Message] {
        let first = !listed
        listed = true
        guard let old = place else {
            // The one just asked for never started.
            if !first, !notice.isEmpty { working = false }
            return []
        }
        let mine = chats.first { number($0["id"]) == old.id && (old.title.isEmpty || $0["title"] as? String == old.title) }
        guard let mine else {
            // Glass started over on the computer, or the chat was closed there.
            place = nil
            chatMode = nil
            waiting = nil
            seen = 0
            working = false
            reply = ""
            asks.removeAll { if case .chat = $0.source { true } else { false } }
            notice = "The last conversation is gone from your Mac. Your next message starts a new one."
            return []
        }
        place = Place(id: old.id, title: mine["title"] as? String ?? "")
        chatMode = mine["mode"] as? String
        let state = mine["state"] as? String
        working = state == "working" || state == "asking"
        return first ? refresh() : []
    }

    private mutating func refresh() -> [Message] {
        guard let place else { return [] }
        waiting = []
        return [["t": "chats", "op": "history", "id": place.id]]
    }

    /// Takes in something that happened in the chat.
    private mutating func take(_ event: Message) {
        if let n = event["n"] as? Int {
            if n <= seen { return }
            seen = n
        }
        let text = event["text"] as? String ?? ""
        switch event["kind"] as? String {
        case "user":
            (reply, notice, streaming, working) = ("", "", false, true)
        case "delta":
            // The first words of a new thing said replace the last.
            reply = streaming ? reply + text : text
            streaming = true
        case "text":
            (reply, streaming) = (text, false)
        case "ask":
            if let ask = Self.ask(event) { add(ask) }
        case "answered":
            if let request = event["request"] as? String { asks.removeAll { $0.source == .chat(request: request) } }
        case "result":
            endTurn()
            if event["ok"] as? Bool != true, !halted, !replaying { notice = event["error"] as? String ?? "Claude stopped." }
            halted = false
        case "error":
            endTurn()
            notice = text
        default: break
        }
    }

    /// Its questions go with the turn (the computer doesn't say so for each).
    private mutating func endTurn() {
        working = false
        streaming = false
        asks.removeAll { if case .chat = $0.source { true } else { false } }
    }

    private mutating func add(_ ask: Ask) {
        if !asks.contains(where: { $0.source == ask.source }) { asks.append(ask) }
    }

    private static func ask(_ event: Message) -> Ask? {
        guard let request = event["request"] as? String else { return nil }
        let name = event["name"] as? String ?? ""
        let input = event["input"] as? Message ?? [:]
        if name == "AskUserQuestion", let questions = input["questions"] as? [Message] {
            let asked = questions.map { q in
                Ask.Question(text: q["question"] as? String ?? "", choices: (q["options"] as? [Message] ?? []).compactMap { $0["label"] as? String })
            }
            return Ask(source: .chat(request: request), title: "", questions: asked)
        }
        let tool = name.components(separatedBy: "__").last?.replacingOccurrences(of: "_", with: " ") ?? name
        // A connector's tool, such as one that sends an email: the computer has put it in words, in full.
        if let question = event["question"] as? String { return Ask(source: .chat(request: request), title: question, detail: event["detail"] as? String ?? "") }
        let said = event["title"] as? String ?? ""
        return Ask(source: .chat(request: request), title: said.isEmpty ? "Allow \(tool)?" : said, detail: detail(tool, input))
    }

    /// Everything the tool was given: what's said yes to has to be there to read.
    private static func detail(_ tool: String, _ input: Message) -> String {
        if tool == "Bash", let command = input["command"] as? String { return command }
        let lines = input.sorted { $0.key < $1.key }.map { key, value in
            if let text = value as? String { return "\(key): \(text)" }
            let data = try? JSONSerialization.data(withJSONObject: value, options: [.fragmentsAllowed, .sortedKeys])
            return "\(key): \(data.map { String(decoding: $0, as: UTF8.self) } ?? "\(value)")"
        }
        return ([tool] + lines).joined(separator: "\n")
    }
}

/// Ids come as JSON numbers.
private func number(_ value: Any?) -> UInt64? { (value as? NSNumber)?.uint64Value }
