// What is on the device, and getting it there or giving it up.
import EngineCore
import Foundation
import Speech
import Translation

/// Seen wrong for about 1 s on a quiet machine and 2.5 s on a busy one.
let warmUp: TimeInterval = 5

/// When the system's translation service started for this user, if it is running.
func serviceStart() -> Date? {
    var pids = [pid_t](repeating: 0, count: Int(proc_listallpids(nil, 0)) + 64)
    let count = proc_listallpids(&pids, Int32(pids.count * MemoryLayout<pid_t>.stride))
    var name = [CChar](repeating: 0, count: 64)
    for pid in pids.prefix(Int(max(count, 0))) {
        guard proc_name(pid, &name, UInt32(name.count)) > 0, String(cString: name) == "translationd" else { continue }
        var info = proc_bsdinfo()
        guard proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &info, Int32(MemoryLayout<proc_bsdinfo>.size)) > 0, info.pbi_uid == getuid() else { continue }
        return Date(timeIntervalSince1970: Double(info.pbi_start_tvsec) + Double(info.pbi_start_tvusec) / 1_000_000)
    }
    return nil
}

/// The `[source, target]` pairs among `codes` whose translation is installed. Each question
/// takes milliseconds and there is one per pair, so not all are asked: languages are
/// downloaded one by one, and the first installed pair names the others through its source.
///
/// A translation service that had gone idle answers "not installed" to everything while
/// it starts. An installed pair proves it awake; finding none is believed
/// once it has been up for `warmUp`, counted from this question where it cannot be seen.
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
    let asked = Date()
    var started: Date?
    var held = await search()
    while held.isEmpty, codes.count > 1 {
        started = started ?? serviceStart()
        guard (started ?? asked).addingTimeInterval(warmUp) > Date() else { break }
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
