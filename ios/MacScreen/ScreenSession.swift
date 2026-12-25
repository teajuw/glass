import CoreMedia
import Foundation

/// How a session is going (`glass_status`).
struct Status: Decodable, Equatable {
    var state = "connecting"
    var msg = "Connecting…"
    var width = 0
    var height = 0
    var codec = ""
    var fps = 0.0
    var ms = 0.0
    var rtt = 0.0
    var decoded = 0
    var dropped = 0
}

/// One connection to a computer. The viewer is used from this one's thread alone, which takes
/// each picture as it comes and hands it straight to the screen.
final class ScreenSession: @unchecked Sendable {
    private let lock = NSLock()
    private var stopped = false
    private var viewport: (UInt32, UInt32)?
    /// Launched with `-stats YES`: the numbers go to the console too, for `ios/compare.mjs`.
    private let logs = UserDefaults.standard.bool(forKey: "stats")

    /// `onPicture` is called on the session's thread, `onStatus` on the main one.
    init(address: String, onPicture: @escaping @Sendable (CVPixelBuffer) -> Void, onStatus: @escaping @MainActor @Sendable (Status) -> Void) {
        let thread = Thread { [self] in run(address, onPicture, onStatus) }
        thread.name = "glass-pictures"
        thread.qualityOfService = .userInteractive
        thread.start()
    }

    func stop() {
        lock.withLock { stopped = true }
    }

    /// The size the picture is shown at, in pixels.
    func show(at size: CGSize) {
        guard size.width >= 1, size.height >= 1 else { return }
        lock.withLock { viewport = (UInt32(size.width), UInt32(size.height)) }
    }

    /// Asks until it answers, or until asking is no use. The first try fails when it's what makes the phone ask about the
    /// local network: nothing gets through until that's allowed.
    private func open(_ address: String, _ tell: (Status) -> Void) -> OpaquePointer? {
        while !lock.withLock({ stopped }) {
            var error: UnsafeMutablePointer<CChar>?
            var again = false
            if let glass = glass_open(address, &error, &again) { return glass }
            let why = error.map { String(cString: $0) } ?? "Can't connect."
            glass_free(error)
            if lock.withLock({ stopped }) { break }
            tell(Status(state: "refused", msg: why))
            if !again { break }
            Thread.sleep(forTimeInterval: 2)
        }
        return nil
    }

    private func run(_ address: String, _ onPicture: (CVPixelBuffer) -> Void, _ onStatus: @escaping @MainActor @Sendable (Status) -> Void) {
        func tell(_ status: Status) {
            DispatchQueue.main.async { onStatus(status) }
        }
        guard let glass = open(address, tell) else { return }
        defer { glass_close(glass) }

        var sent: (UInt32, UInt32)?
        var last = Status()
        var due = ContinuousClock.now
        while true {
            let (stop, size) = lock.withLock { (stopped, viewport) }
            if stop { return }
            if let size, sent == nil || sent! != size {
                glass_viewport(glass, size.0, size.1)
                sent = size
            }
            glass_wait(glass, 100)
            // Freed each time round: this thread has no run loop to do it.
            autoreleasepool {
                if let picture = glass_picture(glass) { onPicture(picture) }
                // The numbers change once a second; twice as often is plenty.
                guard ContinuousClock.now >= due else { return }
                due = .now + .milliseconds(500)
                let text = glass_status(glass)
                defer { glass_free(text) }
                let json = String(cString: text)
                if let status = try? JSONDecoder().decode(Status.self, from: Data(json.utf8)), status != last {
                    last = status
                    if logs { print(json) }
                    tell(status)
                }
            }
        }
    }
}
