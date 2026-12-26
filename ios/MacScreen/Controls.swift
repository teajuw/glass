import SwiftUI

enum Palette {
    static let rest = Color(red: 0.50, green: 0.88, blue: 0.75)
    static let listening = Color(red: 0.09, green: 0.73, blue: 0.54)
    static let working = Color(red: 0.24, green: 0.53, blue: 1)
    static let asking = Color(red: 0.95, green: 0.76, blue: 0.31)
    static let stop = Color(red: 1, green: 0.48, blue: 0.43)
    static let ink = Color(red: 0.02, green: 0.08, blue: 0.06)
    static let panel = Color(red: 0.024, green: 0.067, blue: 0.059)
    static let words = Color(red: 0.92, green: 0.96, blue: 0.945)
}

/// The one round button: talk, done talking, send or stop.
struct RoundButton: View {
    let claude: Claude
    /// There's a bar to type in beside it.
    var typing = false
    var size: CGFloat = 56

    var body: some View {
        let role = claude.role(typing: typing)
        Button { claude.press(typing: typing) } label: {
            Image(systemName: symbol(role)).font(.system(size: size * 0.38, weight: .semibold))
                .frame(width: size, height: size)
                .foregroundStyle(Palette.ink)
                .background(color(role), in: .circle)
                .contentShape(.circle)
        }
        .buttonStyle(.plain)
        .opacity(claude.talk.ready ? 1 : 0.4)
        .disabled(!claude.talk.ready)
        .accessibilityLabel(label(role))
        .accessibilityIdentifier("button")
    }

    private func symbol(_ role: Claude.ButtonRole) -> String {
        switch role {
        case .talk, .finish: "mic.fill"
        case .send: "arrow.up"
        case .stop: "stop.fill"
        }
    }

    private func color(_ role: Claude.ButtonRole) -> Color {
        switch role {
        case .talk, .send: Palette.rest
        // Dim until the microphone is really on.
        case .finish: claude.speech.hearing ? .white : .white.opacity(0.5)
        case .stop: Palette.stop
        }
    }

    private func label(_ role: Claude.ButtonRole) -> String {
        switch role {
        case .talk: "Talk to Claude"
        case .finish: "Finish talking"
        case .send: "Send"
        case .stop: "Stop"
        }
    }
}

/// Upright: where you type, or see what was heard.
struct TalkBar: View {
    @Bindable var claude: Claude
    @FocusState private var focused: Bool

    var body: some View {
        HStack(alignment: .bottom, spacing: 6) {
            if let judged = claude.judged {
                Button { claude.skipWhy() } label: {
                    Label(judged.verdict == .no ? "No" : "Unclear", systemImage: "xmark").labelStyle(.titleAndIcon)
                        .font(.callout.weight(.semibold)).foregroundStyle(Palette.ink)
                        .padding(.horizontal, 14).frame(height: 44)
                        .background(judged.verdict == .no ? Palette.stop : Palette.asking, in: .capsule)
                }
                .buttonStyle(.plain).accessibilityLabel("Skip the reason").accessibilityIdentifier("skip")
            }
            if claude.speech.active {
                Text(claude.speech.text).frame(maxWidth: .infinity, minHeight: 44, alignment: .leading).padding(.leading, 12)
            } else {
                TextField(claude.judged == nil ? "Message" : "Why?", text: $claude.draft, axis: .vertical)
                    .lineLimit(1...5).focused($focused).submitLabel(.send)
                    .frame(minHeight: 44).padding(.leading, 12)
                    .accessibilityIdentifier("message")
                    // Return sends: in a field that grows, it comes as a new line.
                    .onChange(of: claude.draft) { old, new in
                        guard new.count == old.count + 1, new.last == "\n" else { return }
                        claude.draft = old
                        send()
                    }
            }
            RoundButton(claude: claude, typing: true, size: 44)
                .simultaneousGesture(TapGesture().onEnded { focused = false })
        }
        .foregroundStyle(Palette.words)
        .padding(6)
        .background(Palette.panel, in: .rect(cornerRadius: 28))
        .overlay { RoundedRectangle(cornerRadius: 28).strokeBorder(Palette.words.opacity(0.16)) }
    }

    private func send() {
        claude.submit(claude.draft)
        focused = false
    }
}

/// What Claude is asking, and the ways to answer.
struct Approval: View {
    let claude: Claude
    let ask: Ask
    /// Upright a no may get a reason, and it takes the bar's place, so it has the stop button.
    let upright: Bool

    var body: some View {
        VStack(spacing: 10) {
            HStack(alignment: .top) {
                Text(ask.question?.text ?? ask.title).font(.headline).frame(maxWidth: .infinity, alignment: .leading)
                if upright {
                    Button { claude.press(typing: false) } label: {
                        Image(systemName: "stop.fill").font(.footnote).frame(width: 32, height: 32)
                            .foregroundStyle(Palette.asking).background(Palette.ink, in: .circle)
                            .padding(6).contentShape(.rect).padding(-6)
                    }
                    .buttonStyle(.plain).accessibilityLabel("Stop").accessibilityIdentifier("stop")
                }
            }
            if !ask.detail.isEmpty {
                Detail(text: ask.detail).frame(maxHeight: upright ? 160 : 90).fixedSize(horizontal: false, vertical: true)
            }
            if let question = ask.question {
                ScrollView {
                    VStack(spacing: 8) {
                        ForEach(question.choices, id: \.self) { choice in
                            answer(choice, filled: false) { claude.choose(choice) }
                        }
                        answer("Skip", filled: false) { claude.answer(.no, why: false) }
                    }
                }
                .frame(maxHeight: upright ? 300 : 170).fixedSize(horizontal: false, vertical: true)
                .scrollBounceBehavior(.basedOnSize)
            } else if ask.help {
                HStack(spacing: 8) {
                    answer("Can’t", filled: false) { claude.answer(.no, why: false) }
                    answer("Done", filled: true) { claude.answer(.yes, why: false) }
                }
            } else {
                HStack(spacing: 8) {
                    answer("No", filled: false) { claude.answer(.no, why: upright) }
                    answer("Unclear", filled: false) { claude.answer(.unclear, why: upright) }
                    answer("Yes", filled: true) { claude.answer(.yes, why: false) }
                }
            }
        }
        .foregroundStyle(Palette.ink)
        .padding(14)
        .background(Palette.asking, in: .rect(cornerRadius: 28))
        .disabled(!claude.talk.ready)
        .accessibilityElement(children: .contain)
    }

    private func answer(_ title: String, filled: Bool, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title).font(.callout.weight(.semibold)).padding(.horizontal, 12)
                .frame(maxWidth: .infinity, minHeight: 48)
                .foregroundStyle(filled ? Palette.asking : Palette.ink)
                .background { if filled { Capsule().fill(Palette.ink) } else { Capsule().strokeBorder(Palette.ink, lineWidth: 1.5) } }
                .contentShape(.capsule)
        }
        .buttonStyle(.plain)
    }
}

/// What a yes would allow. While some of it is out of sight below, an arrow says so and
/// goes down a page, so nothing in the middle is skipped.
private struct Detail: View {
    let text: String
    @State private var position = ScrollPosition()
    /// Where the next page starts, while there is one.
    @State private var next: CGFloat?
    private let arrow: CGFloat = 36

    var body: some View {
        ScrollView {
            Text(text).font(.footnote.monospaced()).frame(maxWidth: .infinity, alignment: .leading)
        }
        .scrollPosition($position)
        .scrollBounceBehavior(.basedOnSize)
        .onScrollGeometryChange(for: CGFloat?.self) { [arrow] shown in
            let seen = shown.visibleRect, end = shown.contentSize.height
            // The arrow covers the last lines, so they come again on the next page.
            return seen.maxY < end - 4 ? min(seen.maxY - arrow, end - seen.height) : nil
        } action: { next = $1 }
        .overlay(alignment: .bottom) {
            if let next {
                Button { withAnimation { position.scrollTo(y: next) } } label: {
                    Image(systemName: "chevron.down").font(.footnote.weight(.bold))
                        .frame(maxWidth: .infinity, minHeight: arrow, alignment: .bottom)
                        .background(LinearGradient(colors: [Palette.asking.opacity(0), Palette.asking], startPoint: .top, endPoint: .center))
                        .contentShape(.rect)
                }
                .buttonStyle(.plain).accessibilityLabel("More below").accessibilityIdentifier("more")
            }
        }
    }
}

/// The edge of the screen says what's going on.
struct EdgeGlow: View {
    let claude: Claude

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 55, style: .continuous)
        ZStack {
            shape.strokeBorder(color, lineWidth: 14).blur(radius: 12)
            shape.strokeBorder(color, lineWidth: 4)
        }
        .animation(.easeInOut(duration: 0.3), value: color)
        .ignoresSafeArea()
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    private var color: Color {
        if claude.talk.ask != nil { return Palette.asking }
        if claude.speech.hearing { return Palette.listening }
        return claude.talk.working ? Palette.working : .clear
    }
}

/// Where the sideways button can rest.
enum Spot: String, CaseIterable {
    case topLeft, topRight, bottomLeft, bottom, bottomRight

    func center(in size: CGSize, inset: CGFloat) -> CGPoint {
        let (left, right, top, low) = (inset, size.width - inset, inset, size.height - inset)
        return switch self {
        case .topLeft: CGPoint(x: left, y: top)
        case .topRight: CGPoint(x: right, y: top)
        case .bottomLeft: CGPoint(x: left, y: low)
        case .bottom: CGPoint(x: size.width / 2, y: low)
        case .bottomRight: CGPoint(x: right, y: low)
        }
    }

    static func nearest(_ p: CGPoint, in size: CGSize, inset: CGFloat) -> Spot {
        func far(_ s: Spot) -> CGFloat {
            let c = s.center(in: size, inset: inset)
            return hypot(c.x - p.x, c.y - p.y)
        }
        return allCases.min { far($0) < far($1) } ?? .bottomRight
    }

    /// Where words and questions go, to sit beside the button (above it in the middle).
    var alignment: Alignment {
        switch self {
        case .topLeft: .topLeading
        case .topRight: .topTrailing
        case .bottomLeft: .bottomLeading
        case .bottom: .bottom
        case .bottomRight: .bottomTrailing
        }
    }

    var padding: EdgeInsets {
        let clear: CGFloat = 80
        return switch self {
        case .topLeft, .bottomLeft: EdgeInsets(top: 12, leading: clear, bottom: 12, trailing: 12)
        case .topRight, .bottomRight: EdgeInsets(top: 12, leading: 12, bottom: 12, trailing: clear)
        case .bottom: EdgeInsets(top: 12, leading: 12, bottom: clear, trailing: 12)
        }
    }
}

/// Sideways: one button to drag where it's out of the way, and what's said beside it.
struct SidewaysControls: View {
    let claude: Claude
    @AppStorage("spot") private var spot = Spot.bottomRight
    @GestureState private var drag = CGSize.zero
    @State private var showsReply = false

    var body: some View {
        GeometryReader { geo in
            let rest = spot.center(in: geo.size, inset: 40)
            bubble
                .padding(spot.padding)
                .frame(width: geo.size.width, height: geo.size.height, alignment: spot.alignment)
            RoundButton(claude: claude)
                .scaleEffect(drag == .zero ? 1 : 1.12)
                .position(x: rest.x + drag.width, y: rest.y + drag.height)
                .highPriorityGesture(
                    DragGesture(minimumDistance: 8, coordinateSpace: .global)
                        .updating($drag) { value, drag, _ in drag = value.translation }
                        .onEnded { value in
                            let end = CGPoint(x: rest.x + value.translation.width, y: rest.y + value.translation.height)
                            spot = .nearest(end, in: geo.size, inset: 40)
                        }
                )
                .animation(.spring(duration: 0.32), value: spot)
                .animation(.spring(duration: 0.32), value: drag == .zero)
        }
        // Long enough to read, then out of the picture's way.
        .task(id: claude.notice + claude.talk.reply) {
            showsReply = true
            try? await Task.sleep(for: .seconds(6))
            if !Task.isCancelled { showsReply = false }
        }
    }

    @ViewBuilder private var bubble: some View {
        let said = claude.notice.isEmpty ? claude.talk.reply : claude.notice
        if let ask = claude.talk.ask {
            Approval(claude: claude, ask: ask, upright: false).frame(maxWidth: 340)
        } else if claude.speech.active {
            if !claude.speech.text.isEmpty { words(claude.speech.text) }
        } else if claude.talk.paused {
            Paused(claude: claude)
        } else if showsReply, !said.isEmpty {
            words(said)
        }
    }

    private func words(_ text: String) -> some View {
        Text(plain(text)).font(.body.weight(.medium)).lineLimit(5).foregroundStyle(Palette.words)
            .padding(.horizontal, 16).padding(.vertical, 10)
            .background(Palette.panel.opacity(0.92), in: .rect(cornerRadius: 18))
            .frame(maxWidth: 300, alignment: spot.alignment)
            .allowsHitTesting(false)
            .accessibilityIdentifier("reply")
    }
}

/// Claude is paused, which only happens outside this app.
struct Paused: View {
    let claude: Claude

    var body: some View {
        HStack(spacing: 12) {
            Text("Claude is paused on your Mac.").font(.callout)
            Button("Resume") { claude.resume() }.font(.callout.weight(.semibold)).foregroundStyle(Palette.rest)
                .frame(minHeight: 44).accessibilityIdentifier("resume")
        }
        .foregroundStyle(Palette.words)
        .padding(.horizontal, 16)
        .background(Palette.panel.opacity(0.92), in: .rect(cornerRadius: 18))
    }
}

/// Claude's words with their bold and code, without the marks for them.
func plain(_ text: String) -> AttributedString {
    (try? AttributedString(markdown: text, options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace))) ?? AttributedString(text)
}
