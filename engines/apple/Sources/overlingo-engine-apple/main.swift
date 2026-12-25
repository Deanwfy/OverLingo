// Apple's on-device recognition and translation as two plain services over stdio. It
// holds no policy: where a segment ends and what gets translated when is the app's call.
import AVFAudio
import CoreMedia
import EngineCore
import Foundation
import os
import Speech
import Translation

let protocolVersion = 1
let sampleRate: CMTimeScale = 16000

// MARK: - Output

let outputLock = NSLock()

func send(_ message: [String: Any]) {
    guard let data = try? JSONSerialization.data(withJSONObject: message, options: [.sortedKeys, .withoutEscapingSlashes]) else { return }
    outputLock.lock()
    defer { outputLock.unlock() }
    FileHandle.standardOutput.write(data + Data([0x0a]))
}

func log(_ text: String) {
    FileHandle.standardError.write(Data((text + "\n").utf8))
}

struct EngineError: Error {
    let code: String
    let message: String
}

func report(_ error: Error) {
    let known = error as? EngineError
    send(["type": "error", "code": known?.code ?? "engineFailed", "message": known?.message ?? "\(error)"])
}

// MARK: - Recognition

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

// MARK: - Translation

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

// MARK: - Assets

/// The `[source, target]` pairs among `codes` whose translation is installed. Each question
/// takes milliseconds and there is one per pair, so not all are asked: languages are
/// downloaded one by one, and the first installed pair names the others through its source.
///
/// A translation service that had gone idle answers "not installed" to everything for
/// its first second or so. An installed pair proves it awake; finding none is believed
/// only after it has had that long.
func installedPairs(among codes: [String], _ availability: LanguageAvailability) async -> [[String]] {
    func installed(_ source: String, _ target: String) async -> Bool {
        await availability.status(from: language(source), to: language(target)) == .installed
    }
    func search() async -> [String] {
        for source in codes {
            for target in codes where source != target {
                guard await installed(source, target) else { continue }
                var held: [String] = []
                for code in codes {
                    if code == source || code == target { held.append(code) } else if await installed(source, code) { held.append(code) }
                }
                return held
            }
        }
        return []
    }
    let patience = ContinuousClock.now + .seconds(2)
    var held = await search()
    while held.isEmpty, codes.count > 1, ContinuousClock.now < patience {
        try? await Task.sleep(for: .milliseconds(200))
        held = await search()
    }
    var pairs: [[String]] = []
    for source in held {
        for target in held where source != target {
            if await installed(source, target) { pairs.append([source, target]) }
        }
    }
    return pairs
}

func status(languages: [String]) async -> [String: Any] {
    let (speech, dictation) = await installed()
    var recognition: [String: String] = [:]
    for code in languages {
        recognition[code] = await Choice(language: code, speechInstalled: speech, dictationInstalled: dictation).state
    }

    let availability = availability()
    let supported = Set(await availability.supportedLanguages.map(written))
    let translatable = languages.filter { supported.contains(written(language($0))) }
    let pairs = await installedPairs(among: translatable, availability)
    let paired = Set(pairs.joined())
    var translation: [String: String] = [:]
    for code in languages {
        translation[code] = paired.contains(code) ? "installed" : translatable.contains(code) ? "downloadable" : "unsupported"
    }
    let dictationLocales = await DictationTranscriber.supportedLocales
    let held = Set(await AssetInventory.reservedLocales.map(\.language.languageCode))
    return [
        "type": "status",
        "available": SpeechTranscriber.isAvailable || !dictationLocales.isEmpty,
        "recognition": recognition,
        "reserved": languages.filter { held.contains(spoken($0)) },
        "translation": translation,
        "pairs": pairs,
    ]
}

/// The module whose assets a language should get, the newer model's where it has the
/// language, and the locale they are held under.
func module(for code: String) async throws -> (module: any SpeechModule, locale: Locale) {
    let choice = await Choice(language: code, speechInstalled: [], dictationInstalled: [])
    if let locale = choice.speech { return (speechModule(locale), locale) }
    if let locale = choice.dictation { return (dictationModule(locale), locale) }
    throw EngineError(code: "unsupportedLanguage", message: "no recognition for \(code)")
}

/// What a reservation is matched by: the system may hold a variant of the locale asked for.
func spoken(_ code: String) -> Locale.LanguageCode? {
    Locale(identifier: Languages.speech(code)).language.languageCode
}

/// An app may only reserve so many locales. Releases one that `kept` does not need and says
/// whether it did; the system removes the asset minutes later, unless another app holds it.
func makeRoom(keeping kept: [String]) async -> Bool {
    let reserved = await AssetInventory.reservedLocales
    guard reserved.count >= AssetInventory.maximumReservedLocales else { return false }
    let needed = Set(kept.map(spoken))
    guard let spare = reserved.first(where: { !needed.contains($0.language.languageCode) }) else { return false }
    log("releasing \(spare.identifier(.bcp47))")
    return await AssetInventory.release(reservedLocale: spare)
}

/// Gives up the app's hold on the languages' assets, which is all an app can do to remove one.
func release(languages: [String]) async {
    let codes = Set(languages.map(spoken))
    // Only a locale taken from the reservations themselves is accepted.
    for locale in await AssetInventory.reservedLocales where codes.contains(locale.language.languageCode) {
        log("releasing \(locale.identifier(.bcp47))")
        await AssetInventory.release(reservedLocale: locale)
    }
}

func install(_ module: any SpeechModule, under locale: Locale, code: String) async throws {
    // The request reserves the locale. There is none when the asset is already here, and
    // then nothing holds it for this app: the system drops what nobody holds.
    guard let request = try await AssetInventory.assetInstallationRequest(supporting: [module]) else {
        try await AssetInventory.reserve(locale: locale)
        return
    }
    let watcher = Task {
        while !Task.isCancelled {
            send(["type": "progress", "language": code, "fraction": request.progress.fractionCompleted])
            try? await Task.sleep(for: .milliseconds(500))
        }
    }
    defer { watcher.cancel() }
    try await request.downloadAndInstall()
}

func install(languages: [String], keep: [String]) async throws {
    for code in languages {
        let (module, locale) = try await module(for: code)
        do {
            try await install(module, under: locale, code: code)
        } catch {
            guard await makeRoom(keeping: keep + [code]) else {
                throw EngineError(code: "engineFailed", message: "installing \(code): \(error)")
            }
            try await install(module, under: locale, code: code)
        }
    }
    send(["type": "installed"])
}

// MARK: - Serving

func serve() async {
    let (frames, frameSink) = AsyncStream<Frame>.makeStream()
    Thread.detachNewThread {
        var parser = FrameParser()
        while true {
            let data = FileHandle.standardInput.availableData
            if data.isEmpty { break }
            do {
                for frame in try parser.feed(data) { frameSink.yield(frame) }
            } catch {
                log("framing: \(error)")
                break
            }
        }
        frameSink.finish()
    }

    var greeted = false
    var recognition: Recogniser?
    var translations: AsyncStream<(Int, String)>.Continuation?

    for await frame in frames {
        guard case .control(let data) = frame else {
            if case .audio(let pcm) = frame { recognition?.feed(pcm) }
            continue
        }
        guard let message = try? JSONSerialization.jsonObject(with: data) as? [String: Any], let type = message["type"] as? String else {
            report(EngineError(code: "engineFailed", message: "unreadable control message"))
            exit(1)
        }
        guard greeted || type == "hello" else {
            report(EngineError(code: "engineFailed", message: "hello must come first"))
            exit(1)
        }
        let languages = message["languages"] as? [String] ?? []
        do {
            switch type {
            case "hello":
                guard message["protocol"] as? Int == protocolVersion else {
                    throw EngineError(code: "engineFailed", message: "unsupported protocol")
                }
                greeted = true
                send(["type": "hello", "protocol": protocolVersion])
            case "status":
                send(await status(languages: languages))
            case "install":
                try await install(languages: languages, keep: message["keep"] as? [String] ?? [])
            case "release":
                await release(languages: languages)
                send(["type": "released"])
            case "start":
                guard let source = message["source"] as? String, let target = message["target"] as? String else {
                    throw EngineError(code: "engineFailed", message: "start without its languages")
                }
                translations = try await translator(source: source, target: target)
                let opened = try await open(language: source)
                recognition = opened
                send(["type": "ready", "cuts": opened.cuts])
            case "download":
                guard let source = message["source"] as? String else {
                    throw EngineError(code: "engineFailed", message: "download without a language")
                }
                let target = (message["target"] as? String).map(language)
                let (title, prompt) = (message["title"] as? String ?? "", message["prompt"] as? String ?? "")
                let closed = { (prompted: Bool) in send(["type": "closed", "prompted": prompted]) }
                let quiet = message["quiet"] as? Bool == true
                // Not awaited here: the window goes with the process once the app hangs up.
                Task {
                    do {
                        closed(try await download(source: language(source), target: target, title: title, prompt: prompt, instead: quiet ? { closed(true); exit(0) } : nil))
                    } catch {
                        report(error)
                    }
                }
            case "cut":
                recognition?.cut()
            case "translate":
                if let id = message["id"] as? Int, let text = message["text"] as? String {
                    translations?.yield((id, text))
                }
            case "stop":
                // Not awaited here: translations are still answered while the last final forms.
                let closing = recognition
                recognition = nil
                Task {
                    await closing?.finish()
                    send(["type": "drained"])
                }
            default:
                log("unknown message \(type)")
            }
        } catch {
            report(error)
            exit(1)
        }
    }
    exit(0)
}

// The main thread only waits: a download needs it for a window (Download.swift).
Task.detached { await serve() }
CFRunLoopRun()
