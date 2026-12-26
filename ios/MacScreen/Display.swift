import Foundation

/// One of the computer's displays.
struct Display: Decodable, Equatable, Identifiable {
    var id: UInt32
    var x = 0.0
    var y = 0.0
    var builtin = false

    /// From left to right, each with a name to pick it by.
    static func named(_ all: [Display]) -> [(id: UInt32, name: String)] {
        let ordered = all.sorted { ($0.x, $0.y) < ($1.x, $1.y) }
        let others = ordered.filter { !$0.builtin }
        let word = others.count < all.count ? "External" : "Display"
        return ordered.map { display in
            guard let place = others.firstIndex(of: display) else { return (display.id, "Built-in") }
            return (display.id, others.count == 1 ? word : "\(word) \(place + 1)")
        }
    }
}
