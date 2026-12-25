// What the engine says: messages on stdout, its own notes on stderr.
import Foundation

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
