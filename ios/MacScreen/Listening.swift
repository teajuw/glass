import Foundation

/// Tells talking from quiet by how loud the microphone's sound is.
struct Ear {
    /// Loudness of the room itself, in decibels. It follows a quieter room at once and a louder one slowly.
    private var room = -50.0
    /// Seconds since the last sound of talking.
    private(set) var quiet = 0.0

    mutating func hear(_ loudness: Double, for seconds: Double) {
        room = max(-70, min(loudness, room + 2 * seconds))
        quiet = loudness > room + 10 ? 0 : quiet + seconds
    }
}

/// When someone is done talking, so that the words can go.
enum Listening {
    /// `quiet`: seconds without the sound of talking. `still`: seconds without new words, which
    /// come a moment after they're said, so they can't tell on their own.
    static func over(_ words: String, quiet: Double, still: Double) -> Bool {
        if words.isEmpty { return quiet >= 8 || still >= 30 }
        // In a loud room it's never quiet.
        if still >= 10 { return true }
        return quiet >= (unfinished(words) ? 6 : 2.5) && still >= 1
    }

    /// "Write a haiku about" isn't the end of a sentence.
    static func unfinished(_ words: String) -> Bool {
        if words.hasSuffix(",") { return true }
        let last = words.split { !$0.isLetter && $0 != "'" && $0 != "’" }.last.map { $0.lowercased() } ?? ""
        return leading.contains(last)
    }

    private static let leading: Set = [
        "a", "an", "the", "my", "your", "our", "their", "his", "this", "these", "some",
        "and", "or", "but", "so", "because", "if", "when", "while", "then", "that", "which",
        "about", "at", "by", "for", "from", "in", "into", "of", "on", "to", "with", "like", "called", "named", "saying",
        "is", "are", "was", "be", "can", "could", "should", "would", "will", "please", "just", "also",
        "um", "uh", "hmm", "maybe", "say", "write", "type",
    ]
}
