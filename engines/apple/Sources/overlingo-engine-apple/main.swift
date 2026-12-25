// Apple's on-device recognition and translation as two plain services over stdio. It
// holds no policy: where a segment ends and what gets translated when is the app's call.
import EngineCore
import Foundation

let protocolVersion = 1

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
