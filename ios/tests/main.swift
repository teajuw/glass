// Tests of the conversation (MacScreen/Conversation.swift) and of when it's done listening (Listening.swift), without a phone: `ios/tests/run.sh`.
import Foundation

var failed = 0
var name = ""
func test(_ what: String, _ body: () -> Void) {
    name = what
    let before = failed
    body()
    print("\(failed == before ? "ok  " : "FAIL") \(what)")
}
func expect(_ ok: Bool, _ what: String = "", line: Int = #line) {
    if !ok {
        failed += 1
        print("     line \(line): \(what)")
    }
}
/// As it comes from the computer: parsed JSON, not Swift values.
func json(_ text: String) -> Message { try! JSONSerialization.jsonObject(with: Data(text.utf8)) as! Message }
func ops(_ out: [Message]) -> [String] { out.map { $0["op"] as? String ?? $0["t"] as! String } }

let welcome = json(#"{"t":"welcome","features":{"chats":true}}"#)
func list(_ state: String, id: Int = 1, title: String = "hi", mode: String = "default") -> Message {
    json(#"{"t":"chats","op":"list","chats":[{"id":\#(id),"title":"\#(title)","mode":"\#(mode)","state":"\#(state)"}]}"#)
}
func event(_ body: String, id: Int = 1) -> Message { json(#"{"t":"chats","op":"event","id":\#(id),"event":\#(body)}"#) }
func history(_ events: String) -> Message { json(#"{"t":"chats","op":"history","id":1,"events":[\#(events)]}"#) }
let bash = #"{"n":3,"kind":"ask","request":"r1","name":"Bash","title":"Say it back","summary":"echo hi","input":{"command":"echo hi\necho there"}}"#

/// Connected, with a chat that Claude is working in.
func working() -> Conversation {
    var c = Conversation()
    _ = c.hear(welcome)
    _ = c.hear(json(#"{"t":"chats","op":"list","chats":[]}"#))
    _ = c.say("hi")
    _ = c.hear(json(#"{"t":"chats","op":"started","id":1,"req":1}"#))
    _ = c.hear(history(#"{"n":1,"kind":"user","text":"hi"}"#))
    _ = c.hear(list("working"))
    return c
}
func asking() -> Conversation {
    var c = working()
    _ = c.hear(event(bash))
    return c
}

test("nothing is said before the computer lets us in") {
    var c = Conversation()
    expect(c.say("hi").isEmpty)
    _ = c.hear(json(#"{"t":"welcome","features":{"chats":false}}"#))
    expect(c.say("hi").isEmpty)
    expect(!c.notice.isEmpty)
}
test("the first message starts a chat that asks first, and the next goes to it") {
    var c = Conversation()
    _ = c.hear(welcome)
    let start = c.say(" hi ")
    expect(ops(start) == ["start"] && start[0]["mode"] as? String == "default")
    expect((start[0]["text"] as! String).hasPrefix("hi\n"))
    expect(c.working)
    expect(ops(c.hear(json(#"{"t":"chats","op":"started","id":1,"req":1}"#))) == ["history"])
    _ = c.hear(list("working"))
    expect(c.place == .init(id: 1, title: "hi"))
    let next = c.say("more")
    expect(ops(next) == ["send"] && next[0]["id"] as? UInt64 == 1)
}
test("another viewer's new chat isn't ours") {
    var c = Conversation()
    _ = c.hear(welcome)
    _ = c.say("hi")
    _ = c.hear(json(#"{"t":"chats","op":"started","id":9,"req":77}"#))
    expect(c.place == nil)
}
test("a reply streams in, then settles") {
    var c = working()
    _ = c.hear(event(#"{"kind":"delta","text":"Looking "}"#))
    _ = c.hear(event(#"{"kind":"delta","text":"now"}"#))
    expect(c.reply == "Looking now")
    _ = c.hear(event(#"{"n":2,"kind":"text","text":"Looking now."}"#))
    expect(c.reply == "Looking now.")
    _ = c.hear(event(#"{"kind":"delta","text":"Done"}"#))
    expect(c.reply == "Done")
    _ = c.hear(event(#"{"n":3,"kind":"result","ok":true}"#))
    expect(!c.working && c.reply == "Done" && c.notice.isEmpty)
}
test("another chat's news stays out") {
    var c = working()
    _ = c.hear(event(bash, id: 2))
    expect(c.ask == nil)
}
test("yes allows it, once") {
    var c = asking()
    expect(c.ask?.title == "Say it back" && c.ask?.detail == "echo hi\necho there")
    let out = c.answer(.yes)
    expect(ops(out) == ["answer"] && out[0]["allow"] as? Bool == true && out[0]["request"] as? String == "r1")
    expect(c.ask == nil && c.answer(.yes).isEmpty)
}
test("an email through a connector is shown in full") {
    var c = working()
    _ = c.hear(event(#"{"n":3,"kind":"ask","request":"m","name":"mcp__claude_ai_Gmail__send_message","question":"Send message with Gmail?","detail":"To: sam@example.com\n\nBody:\nHi","input":{"to":"sam@example.com","body":"Hi"}}"#))
    expect(c.ask?.title == "Send message with Gmail?" && c.ask?.detail == "To: sam@example.com\n\nBody:\nHi")
}
test("no turns it down, without a note") {
    var c = asking()
    let out = c.answer(.no)
    expect(out[0]["allow"] as? Bool == false && out[0]["note"] == nil && out[0]["unclear"] == nil)
}
test("unclear turns it down too, and asks to explain") {
    var c = asking()
    let out = c.answer(.unclear)
    expect(out[0]["allow"] as? Bool == false && out[0]["note"] as? String == Conversation.unsure && out[0]["unclear"] as? Bool == true)
}
test("answered elsewhere, a question goes away") {
    var c = asking()
    _ = c.hear(event(#"{"n":4,"kind":"answered","request":"r1","allow":true}"#))
    expect(c.ask == nil)
}
test("Claude's own choices are asked one at a time") {
    var c = working()
    _ = c.hear(event(#"{"n":2,"kind":"ask","request":"q","name":"AskUserQuestion","input":{"questions":[{"question":"Which?","options":[{"label":"A"},{"label":"B"}]},{"question":"When?","options":[{"label":"Now"}]}]}}"#))
    expect(c.ask?.question?.choices == ["A", "B"])
    expect(c.choose("B").isEmpty && c.ask?.question?.text == "When?")
    let out = c.choose("Now")
    expect(out[0]["answers"] as? [String: String] == ["Which?": "B", "When?": "Now"] && out[0]["allow"] as? Bool == true)
}
test("a question through Glass's tools is answered to Glass") {
    var c = working()
    _ = c.hear(json(#"{"t":"agentAsk","id":4503599627370495,"kind":"confirm","text":"Send it?"}"#))
    let out = c.answer(.unclear)
    expect(out[0]["t"] as? String == "agentAnswer" && out[0]["id"] as? UInt64 == 4503599627370495)
    expect(out[0]["ok"] as? Bool == false && out[0]["note"] != nil)
    _ = c.hear(json(#"{"t":"agentAsk","id":5,"kind":"consent","text":"Let me in?"}"#))
    expect(c.ask == nil)
}
test("stop ends the turn and holds Claude off until the next message") {
    var c = asking()
    expect(ops(c.stop()) == ["interrupt", "stop"])
    _ = c.hear(json(#"{"t":"agentStatus","status":{"paused":false,"stopped":true}}"#))
    _ = c.hear(event(#"{"n":4,"kind":"result","ok":false,"error":"Interrupted"}"#))
    expect(!c.working && c.ask == nil && c.notice.isEmpty)
    expect(ops(c.say("go on")) == ["allow", "send"])
}
test("a pause made elsewhere shows, and only resume ends it") {
    var c = working()
    _ = c.hear(json(#"{"t":"agentStatus","status":{"paused":true,"stopped":false}}"#))
    expect(c.paused && ops(c.say("hi")) == ["send"])
    expect(ops(c.resume()) == ["resume"])
}
test("a failure that wasn't asked for is said") {
    var c = working()
    _ = c.hear(event(#"{"n":2,"kind":"result","ok":false,"error":"Out of usage"}"#))
    expect(c.notice == "Out of usage")
}
test("a chat that can't start says why, and isn't working") {
    var c = Conversation()
    _ = c.hear(welcome)
    _ = c.hear(json(#"{"t":"chats","op":"list","chats":[]}"#))
    _ = c.say("hi")
    expect(ops(c.hear(json(#"{"t":"error","msg":"Claude Code isn't installed."}"#))) == ["list"])
    _ = c.hear(json(#"{"t":"chats","op":"list","chats":[]}"#))
    expect(!c.working && c.notice.contains("installed"))
}
test("back from the background, the question is still there and nothing doubles") {
    var c = asking()
    _ = c.lost()
    expect(c.answer(.yes).isEmpty && c.say("hi").isEmpty)
    _ = c.hear(welcome)
    expect(ops(c.hear(list("asking"))) == ["history"])
    _ = c.hear(event(bash))
    _ = c.hear(history(#"{"n":1,"kind":"user","text":"hi"},{"n":2,"kind":"text","text":"May I?"},\#(bash)"#))
    expect(c.asks.count == 1 && c.reply == "May I?" && c.working)
}
test("an older turn's end doesn't hide the one under way") {
    var c = working()
    _ = c.hear(welcome)
    _ = c.hear(list("working"))
    _ = c.hear(history(#"{"n":1,"kind":"user","text":"a"},{"n":2,"kind":"result","ok":false,"error":"Interrupted"},{"n":3,"kind":"user","text":"b"}"#))
    expect(c.working && c.notice.isEmpty)
}
test("after Glass restarts, the lost conversation is said and a new one starts") {
    var c = Conversation(place: .init(id: 1, title: "old"))
    _ = c.hear(welcome)
    expect(c.hear(list("idle", title: "someone else's")).isEmpty)
    expect(c.place == nil && !c.notice.isEmpty)
    expect(ops(c.say("hi")) == ["start"])
}
test("a change to Auto reaches the chat with the next message, and so does one back") {
    var c = working()
    c.mode = .auto
    expect(ops(c.say("hi")) == ["configure", "send"])
    _ = c.hear(list("idle", mode: "bypassPermissions"))
    c.mode = .ask
    let out = c.say("hi")
    expect(ops(out) == ["configure", "send"] && out[0]["mode"] as? String == "default")
}
test("the last two points make the route") {
    var c = working()
    for x in ["0.1", "0.2", "0.3"] { _ = c.hear(json(#"{"t":"agentAction","kind":"click","detail":"","display":1,"x":\#(x),"y":0.5}"#)) }
    expect(c.points.map(\.x) == [0.2, 0.3])
    _ = c.hear(json(#"{"t":"agentAction","kind":"type","detail":"","display":null,"x":null,"y":null}"#))
    expect(c.points.count == 2)
}
/// A tenth of a second of sound at a time, as loud as given.
func hear(_ ear: inout Ear, _ loudness: Double, _ seconds: Double) {
    for _ in 0..<Int((seconds * 10).rounded()) { ear.hear(loudness, for: 0.1) }
}
test("words that come late don't end it while someone's still talking") {
    var ear = Ear()
    hear(&ear, -60, 0.5)
    hear(&ear, -25, 4)
    expect(ear.quiet == 0)
    expect(!Listening.over("Open TextEdit and write a haiku", quiet: ear.quiet, still: 3))
}
test("quiet after a whole sentence ends it, a breath doesn't") {
    var ear = Ear()
    hear(&ear, -25, 1)
    hear(&ear, -60, 1.5)
    expect(!Listening.over("Open TextEdit.", quiet: ear.quiet, still: 1.5))
    hear(&ear, -60, 1.2)
    expect(Listening.over("Open TextEdit.", quiet: ear.quiet, still: 2.7))
}
test("a sentence that's not finished gets longer") {
    expect(!Listening.over("Write a haiku about", quiet: 4, still: 4))
    expect(!Listening.over("Write a haiku about.", quiet: 4, still: 4))
    expect(Listening.over("Write a haiku about", quiet: 6, still: 6))
    expect(Listening.over("Write a haiku about the ocean", quiet: 2.6, still: 2))
}
test("a steady noise becomes quiet, and a voice above it is still heard") {
    var ear = Ear()
    hear(&ear, -35, 20)
    expect(ear.quiet > 5, "\(ear.quiet)")
    hear(&ear, -15, 0.3)
    expect(ear.quiet == 0)
}
test("nobody talking ends it, and so does a room that's never quiet") {
    expect(!Listening.over("", quiet: 7, still: 7) && Listening.over("", quiet: 8, still: 8))
    expect(Listening.over("Open TextEdit", quiet: 0, still: 10))
}
test("displays are named from left to right, the built-in one by what it is") {
    func names(_ all: [Display]) -> [String] { Display.named(all).map { "\($0.id) \($0.name)" } }
    let (own, left, right) = (Display(id: 1, builtin: true), Display(id: 5, x: -1920), Display(id: 9, x: 1440))
    expect(names([own, left]) == ["5 External", "1 Built-in"])
    expect(names([right, own, left]) == ["5 External 1", "1 Built-in", "9 External 2"])
    expect(names([right, left]) == ["5 Display 1", "9 Display 2"])
}
print(failed == 0 ? "All passed." : "\(failed) failed.")
exit(failed == 0 ? 0 : 1)
