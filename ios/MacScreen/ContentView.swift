import SwiftUI

struct ContentView: View {
    /// The computer opened last, opened again at launch.
    @AppStorage("address") private var saved = ""
    @Environment(\.scenePhase) private var phase
    @Environment(\.verticalSizeClass) private var height
    @State private var viewer = Viewer()
    /// The saved computer is opened once: closing it has to stay closed.
    @State private var launched = false
    /// Delay and frames a second, for testing: launch with `-stats YES`.
    private let showsNumbers = UserDefaults.standard.bool(forKey: "stats")

    var body: some View {
        ZStack {
            if viewer.address == nil {
                AddressView(address: saved, claude: viewer.claude) { viewer.open($0) }
            } else {
                screen
            }
        }
        .preferredColorScheme(.dark)
        .onAppear {
            if !launched, !saved.isEmpty { viewer.open(saved) }
            launched = true
        }
        .onChange(of: viewer.status.state) { _, state in
            // Kept once it works. A token or a link's code isn't: the viewer remembers those.
            if state == "live", let address = viewer.address { saved = Viewer.place(address) }
        }
        .onChange(of: phase) { _, phase in
            // An app in the background is paused and its connection dies: a new one on the way
            // back is quicker than waiting for the old one to be given up on.
            switch phase {
            case .background: viewer.pause()
            case .active: viewer.resume()
            default: break
            }
        }
    }

    private var screen: some View {
        let status = viewer.status
        let sideways = height == .compact
        let shape = status.width > 0 && status.height > 0 ? CGFloat(status.width) / CGFloat(status.height) : 1.6
        return ZStack {
            Color.black.ignoresSafeArea()
            VStack(spacing: 0) {
                // The same view either way, so turning the phone doesn't restart the picture.
                ScreenView(view: viewer.view)
                    .aspectRatio(shape, contentMode: .fit)
                    // Sideways it has the whole screen, and sits in the middle.
                    .frame(maxWidth: .infinity, maxHeight: sideways ? .infinity : nil)
                    .ignoresSafeArea(edges: sideways ? .all : [])
                if !sideways { UprightControls(claude: viewer.claude) }
            }
            if sideways { SidewaysControls(claude: viewer.claude) }
            if status.state != "live" {
                Text(status.msg).multilineTextAlignment(.center).padding()
                    .background(.black.opacity(0.6), in: .rect(cornerRadius: 12)).padding()
            }
            EdgeGlow(claude: viewer.claude)
        }
        .overlay(alignment: .topLeading) { if showsNumbers { numbers } }
        .overlay(alignment: .topTrailing) {
            // Sideways there's only the one button.
            if !sideways {
                HStack(spacing: 0) {
                    if status.state == "live", status.displays.count > 1 { displays }
                    Button { viewer.close() } label: { corner("xmark") }
                        .buttonStyle(.plain).accessibilityLabel("Close")
                }
            }
        }
        .persistentSystemOverlays(.hidden)
        .statusBarHidden()
    }

    /// Which of the computer's displays to look at.
    private var displays: some View {
        Menu {
            Picker("Display", selection: Binding { viewer.status.display } set: { if let id = $0 { viewer.show(display: id) } }) {
                ForEach(Display.named(viewer.status.displays), id: \.id) { Text($0.name).tag(Optional($0.id)) }
            }
        } label: { corner("display") }
            .buttonStyle(.plain).accessibilityLabel("Display").accessibilityIdentifier("displays")
    }

    private func corner(_ symbol: String) -> some View {
        Image(systemName: symbol).font(.footnote.weight(.bold)).foregroundStyle(.white)
            .frame(width: 30, height: 30).background(.black.opacity(0.5), in: .circle)
            .frame(width: 44, height: 44).contentShape(.rect)
    }

    private var numbers: some View {
        let s = viewer.status
        // One under the other when sideways, to fit in the black beside the picture.
        let gap = height == .compact ? "\n" : "  "
        return Text(["\(Int(s.ms.rounded())) ms", "\(Int(s.fps.rounded())) fps", s.codec].joined(separator: gap))
            .font(.caption.monospacedDigit()).padding(6)
            .background(.black.opacity(0.5), in: .rect(cornerRadius: 6)).padding(8)
            .opacity(s.state == "live" ? 1 : 0)
            .accessibilityIdentifier("numbers")
    }
}

/// Upright, under the picture: Claude's words, then the bar or what Claude is asking.
struct UprightControls: View {
    let claude: Claude

    var body: some View {
        VStack(spacing: 10) {
            ScrollView {
                VStack(alignment: .leading, spacing: 8) {
                    if !claude.talk.reply.isEmpty {
                        Text(plain(claude.talk.reply)).font(.title3).accessibilityIdentifier("reply")
                    }
                    if !claude.notice.isEmpty {
                        Text(claude.notice).font(.callout).foregroundStyle(Palette.asking).accessibilityIdentifier("notice")
                    }
                }
                .foregroundStyle(Palette.words).textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 20).padding(.top, 14)
            }
            .defaultScrollAnchor(.bottom)
            .scrollBounceBehavior(.basedOnSize)
            .scrollDismissesKeyboard(.interactively)
            if claude.talk.paused { Paused(claude: claude) }
            Group {
                if let ask = claude.talk.ask {
                    Approval(claude: claude, ask: ask, upright: true)
                } else {
                    TalkBar(claude: claude)
                }
            }
            .padding(.horizontal, 12).padding(.bottom, 8)
        }
    }
}

struct AddressView: View {
    @State var address: String
    @Bindable var claude: Claude
    let open: (String) -> Void

    var body: some View {
        VStack(spacing: 16) {
            TextField("Your Mac's address", text: $address)
                .textFieldStyle(.roundedBorder).keyboardType(.URL)
                .textInputAutocapitalization(.never).autocorrectionDisabled()
                .onSubmit(go)
            Picker("Claude", selection: $claude.mode) {
                Text("Asks first").tag(Conversation.Mode.ask)
                Text("Auto").tag(Conversation.Mode.auto)
            }
            .pickerStyle(.segmented)
            Button("Open", action: go).buttonStyle(.borderedProminent).disabled(trimmed.isEmpty)
        }
        .padding().frame(maxWidth: 420)
    }

    private var trimmed: String { address.trimmingCharacters(in: .whitespacesAndNewlines) }
    private func go() { if !trimmed.isEmpty { open(trimmed) } }
}

/// The computer being shown, and the connection to it while the app is in front.
@MainActor @Observable final class Viewer {
    private(set) var address: String?
    private(set) var status = Status()
    let claude = Claude()
    @ObservationIgnored let view = PictureView()
    @ObservationIgnored private var session: ScreenSession?
    @ObservationIgnored private var size = CGSize.zero
    /// Counts connections, to tell the current one's news from an old one's.
    @ObservationIgnored private var turn = 0

    init() {
        view.onSize = { [weak self] size in
            self?.size = size
            self?.session?.show(at: size)
        }
        claude.send = { [weak self] in self?.send($0) }
    }

    private func send(_ message: Message) {
        guard let data = try? JSONSerialization.data(withJSONObject: message) else { return }
        session?.send(String(decoding: data, as: UTF8.self))
    }

    /// Kept for this computer, which goes back to its main display when nobody's looking.
    func show(display: UInt32) {
        guard let address else { return }
        chosen[Self.place(address)] = Int(display)
        send(["t": "selectDisplay", "id": display])
    }

    private var chosen: [String: Int] {
        get { UserDefaults.standard.dictionary(forKey: "displays") as? [String: Int] ?? [:] }
        set { UserDefaults.standard.set(newValue, forKey: "displays") }
    }

    /// An address without the token or a link's code in it.
    static func place(_ address: String) -> String { String(address.prefix { $0 != "#" }) }

    func open(_ address: String) {
        self.address = address
        connect(fresh: true)
    }

    func close() {
        // Nothing the old session still has to say, or show, counts from here.
        turn += 1
        pause()
        status = Status()
        address = nil
    }

    func pause() {
        claude.pause()
        session?.stop()
        session = nil
        UIApplication.shared.isIdleTimerDisabled = false
    }

    func resume() {
        if address != nil, session == nil { connect() }
    }

    /// `fresh`: to a computer just opened, not back to the one on screen.
    private func connect(fresh: Bool = false) {
        guard let address else { return }
        session?.stop()
        status = Status()
        let sink = view.sink
        if fresh { sink.clear() }
        turn += 1
        let mine = turn
        let new = ScreenSession(address: address, onPicture: { sink.show($0) }, onStatus: { [weak self] status in
            // Word from a session that was replaced doesn't count.
            guard let self, self.turn == mine else { return }
            let was = self.status
            if status.state != "live", was.state == "live" { claude.pause() }
            self.status = status
            if status.state == "live", was.state != "live", let id = chosen[Self.place(address)].map({ UInt32(truncatingIfNeeded: $0) }),
               id != status.display, status.displays.contains(where: { $0.id == id }) {
                send(["t": "selectDisplay", "id": id])
            }
            if status.display != was.display { view.hideMarker() }
            // Watching isn't touching: without this the phone would lock itself.
            UIApplication.shared.isIdleTimerDisabled = status.state == "live" && self.session != nil
            view.pictureSize = CGSize(width: status.width, height: status.height)
        }, onMessages: { [weak self] data in
            guard let self, self.turn == mine else { return }
            let before = claude.talk.points
            claude.hear(data)
            if claude.talk.points != before { point() }
        })
        new.show(at: size)
        session = new
    }

    /// Marks where Claude pointed, if that's on the display shown here.
    private func point() {
        let points = claude.talk.points.filter { $0.display == status.display }.map { CGPoint(x: $0.x, y: $0.y) }
        guard let last = points.last, claude.talk.points.last?.display == status.display else { return }
        view.point(at: last, from: points.count > 1 ? points.first : nil)
    }
}
