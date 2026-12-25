import Foundation

/// The catalog's language codes, as the system's frameworks name them.
public enum Languages {
    /// The locale to ask a recogniser for: the language's main region. For a bare language
    /// the system answers with any variant, a different one from run to run.
    public static func speech(_ code: String) -> String {
        let language = Locale.Language(identifier: code)
        guard language.region == nil, let region = Locale.Language(identifier: language.maximalIdentifier).region else { return code }
        return "\(code)-\(region.identifier)"
    }

    public static func translation(_ code: String) -> String {
        code == "zh" ? "zh-Hans" : code
    }
}

public enum Model: String {
    case speech
    case dictation
}

/// Whether a forced final is safe: `pauses` when it is clean in a pause, `never` when the
/// recogniser finalises by itself or a forced final garbles what follows.
public func cuts(model: Model, language: String) -> String {
    // The newer model was measured in English (garbled) and Chinese (clean) only; any
    // other language stays untouched until it has been measured too.
    model == .dictation || language == "zh" ? "pauses" : "never"
}

/// The system writes a space before some full-width punctuation ("大家好 ，").
public func tidy(_ text: String) -> String {
    var result = ""
    result.reserveCapacity(text.utf8.count)
    for character in text {
        if "，。？！、；：".contains(character) {
            while result.last == " " { result.removeLast() }
        }
        result.append(character)
    }
    return result
}
