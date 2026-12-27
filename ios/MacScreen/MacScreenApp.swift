import SwiftUI

@main
struct MacScreenApp: App {
    init() {
        // Lines as they come, also when the console is a pipe (`-stats YES`).
        setlinebuf(stdout)
        let dir = URL.applicationSupportDirectory
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        glass_start(dir.path, UIDevice.current.name, Double(UIScreen.main.maximumFramesPerSecond))
    }

    var body: some Scene {
        WindowGroup { ContentView() }
    }
}
