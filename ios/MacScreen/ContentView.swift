import SwiftUI

struct ContentView: View {
    /// The computer opened last, opened again at launch.
    @AppStorage("address") private var saved = ""
    @Environment(\.scenePhase) private var phase
    @Environment(\.verticalSizeClass) private var height
    @State private var viewer = Viewer()
    /// The saved computer is opened once: closing it has to stay closed.
    @State private var launched = false

    var body: some View {
        ZStack {
            if viewer.address == nil {
                AddressView(address: saved) { viewer.open($0) }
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
            if state == "live", let address = viewer.address { saved = String(address.prefix { $0 != "#" }) }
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
        ZStack {
            ScreenView(view: viewer.view).ignoresSafeArea()
            if viewer.status.state != "live" {
                Text(viewer.status.msg).multilineTextAlignment(.center).padding()
                    .background(.black.opacity(0.6), in: .rect(cornerRadius: 12)).padding()
            }
        }
        .overlay(alignment: .topLeading) { numbers }
        .overlay(alignment: .topTrailing) {
            Button("Close", systemImage: "xmark") { viewer.close() }
                .labelStyle(.iconOnly).padding(12).background(.black.opacity(0.5), in: .circle).padding(8)
        }
        .persistentSystemOverlays(.hidden)
        .statusBarHidden()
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

struct AddressView: View {
    @State var address: String
    let open: (String) -> Void

    var body: some View {
        VStack(spacing: 16) {
            TextField("Your Mac's address", text: $address)
                .textFieldStyle(.roundedBorder).keyboardType(.URL)
                .textInputAutocapitalization(.never).autocorrectionDisabled()
                .onSubmit(go)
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
    }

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
            self.status = status
            // Watching isn't touching: without this the phone would lock itself.
            UIApplication.shared.isIdleTimerDisabled = status.state == "live" && self.session != nil
        })
        new.show(at: size)
        session = new
    }
}
