import AVFAudio
import CoreMedia
import EngineCore
import Foundation
import os
import Speech

let sampleRate: CMTimeScale = 16000

struct Recogniser {
    let cuts: String
    let feed: (Data) -> Void
    let cut: () -> Void
    let finish: () async -> Void
}

func identifiers(_ locales: [Locale]) -> Set<String> {
    Set(locales.map { $0.identifier(.bcp47) })
}

/// The locale each model would use for a language, and whether its asset is on the device.
struct Choice {
    var speech: Locale?
    var speechInstalled = false
    var dictation: Locale?
    var dictationInstalled = false

    init(language: String, speechInstalled: Set<String>, dictationInstalled: Set<String>) async {
        let wanted = Locale(identifier: Languages.speech(language))
        if SpeechTranscriber.isAvailable {
            speech = await SpeechTranscriber.supportedLocale(equivalentTo: wanted)
        }
        dictation = await DictationTranscriber.supportedLocale(equivalentTo: wanted)
        self.speechInstalled = speech.map { speechInstalled.contains($0.identifier(.bcp47)) } ?? false
        self.dictationInstalled = dictation.map { dictationInstalled.contains($0.identifier(.bcp47)) } ?? false
    }

    var state: String {
        speechInstalled || dictationInstalled ? "installed" : speech != nil || dictation != nil ? "downloadable" : "unsupported"
    }
}

// One place for each model's preset: assets are installed for the module that will run.
func speechModule(_ locale: Locale) -> SpeechTranscriber {
    SpeechTranscriber(locale: locale, preset: .progressiveTranscription)
}

func dictationModule(_ locale: Locale) -> DictationTranscriber {
    DictationTranscriber(locale: locale, preset: .progressiveLongDictation)
}

func installed() async -> (speech: Set<String>, dictation: Set<String>) {
    (identifiers(await SpeechTranscriber.installedLocales), identifiers(await DictationTranscriber.installedLocales))
}

func recogniser<Module: SpeechModule>(
    _ module: Module, model: Model, language: String, text: @escaping @Sendable (Module.Result) -> AttributedString
) async throws -> Recogniser {
    let analyzer = SpeechAnalyzer(modules: [module], options: .init(priority: .userInitiated, modelRetention: .processLifetime))
    guard let format = await SpeechAnalyzer.bestAvailableAudioFormat(compatibleWith: [module]) else {
        throw EngineError(code: "languagePackMissing", message: "no audio format: the assets are not usable")
    }
    guard format.sampleRate == Double(sampleRate), format.channelCount == 1, format.commonFormat == .pcmFormatInt16 else {
        throw EngineError(code: "engineFailed", message: "unexpected audio format \(format)")
    }
    // Loads the model now, so the first words are not lost to warm-up.
    try await analyzer.prepareToAnalyze(in: format)

    let (stream, input) = AsyncStream<AnalyzerInput>.makeStream()
    let spaced = ["zh", "yue", "ja"].contains(language)
    let reader = Task {
        do {
            for try await result in module.results {
                let raw = String(text(result).characters)
                send(["type": "text", "text": spaced ? tidy(raw) : raw, "final": result.isFinal])
            }
        } catch {
            report(error)
        }
    }
    try await analyzer.start(inputSequence: stream)

    let fed = OSAllocatedUnfairLock(initialState: 0)
    return Recogniser(
        cuts: cuts(model: model, language: language),
        feed: { data in
            let count = data.count / 2
            guard count > 0, let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(count)) else { return }
            buffer.frameLength = AVAudioFrameCount(count)
            data.withUnsafeBytes { bytes in
                _ = memcpy(buffer.int16ChannelData![0], bytes.baseAddress!, count * 2)
            }
            let start = fed.withLock { total in
                defer { total += count }
                return total
            }
            input.yield(AnalyzerInput(buffer: buffer, bufferStartTime: CMTime(value: CMTimeValue(start), timescale: sampleRate)))
        },
        cut: {
            // Whatever time is given, everything heard so far is finalised.
            let through = CMTime(value: CMTimeValue(fed.withLock { $0 }), timescale: sampleRate)
            Task { try? await analyzer.finalize(through: through) }
        },
        finish: {
            input.finish()
            try? await analyzer.finalizeAndFinishThroughEndOfInput()
            _ = await reader.result
        }
    )
}

/// The newer model where it has the language on the device, the dictation model otherwise.
func open(language: String) async throws -> Recogniser {
    let (speech, dictation) = await installed()
    let choice = await Choice(language: language, speechInstalled: speech, dictationInstalled: dictation)
    if choice.speechInstalled, let locale = choice.speech {
        log("recognition: speech \(locale.identifier(.bcp47))")
        return try await recogniser(speechModule(locale), model: .speech, language: language) { $0.text }
    }
    if choice.dictationInstalled, let locale = choice.dictation {
        log("recognition: dictation \(locale.identifier(.bcp47))")
        return try await recogniser(dictationModule(locale), model: .dictation, language: language) { $0.text }
    }
    throw EngineError(code: choice.state == "unsupported" ? "unsupportedLanguage" : "languagePackMissing", message: "recognition for \(language) is \(choice.state)")
}
