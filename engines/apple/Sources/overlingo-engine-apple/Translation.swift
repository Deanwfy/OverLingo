import EngineCore
import Foundation
import Translation

func language(_ code: String) -> Locale.Language {
    Locale.Language(identifier: Languages.translation(code))
}

/// A language without its region: the system lists Arabic as ar-AE, and any Arabic will do.
func written(_ language: Locale.Language) -> String {
    let full = Locale.Language(identifier: language.maximalIdentifier)
    return "\(full.languageCode?.identifier ?? "")-\(full.script?.identifier ?? "")"
}

func availability() -> LanguageAvailability {
    if #available(macOS 26.4, *) {
        LanguageAvailability(preferredStrategy: .lowLatency)
    } else {
        LanguageAvailability()
    }
}

/// Answers `translate` requests in the order they arrive. The session only works from the
/// task that made it.
func translator(source: String, target: String) async throws -> AsyncStream<(Int, String)>.Continuation {
    let (from, to) = (language(source), language(target))
    let (requests, sink) = AsyncStream<(Int, String)>.makeStream()
    let (ready, warmed) = AsyncStream<Error?>.makeStream()
    Task {
        let session = if #available(macOS 26.4, *) {
            TranslationSession(installedSource: from, target: to, preferredStrategy: .lowLatency)
        } else {
            TranslationSession(installedSource: from, target: to)
        }
        do {
            // Loads the model, and is the one sure test that the pair is on the device:
            // the availability query has answered wrongly while the system service woke.
            _ = try await session.translate("1")
            warmed.yield(nil)
        } catch {
            warmed.yield(error)
            return
        }
        for await (id, text) in requests {
            do {
                send(["type": "translation", "id": id, "text": try await session.translate(text).targetText])
            } catch {
                send(["type": "translation", "id": id, "error": "\(error)"])
            }
        }
    }
    for await error in ready {
        guard let error else { break }
        let missing = TranslationError.notInstalled ~= error
        let unsupported = TranslationError.unsupportedLanguagePairing ~= error || TranslationError.unsupportedSourceLanguage ~= error || TranslationError.unsupportedTargetLanguage ~= error
        throw EngineError(
            code: missing ? "languagePackMissing" : unsupported ? "unsupportedLanguage" : "engineFailed",
            message: "translation \(source) to \(target): \(error)"
        )
    }
    return sink
}
