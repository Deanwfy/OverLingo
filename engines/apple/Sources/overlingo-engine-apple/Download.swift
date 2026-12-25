// The one piece of interface the engine has. A translation language can only be downloaded
// through the system's own sheet, and that sheet needs a window to hang from.
import AppKit
import SwiftUI
import Translation

private struct Prompt: View {
    let source: Locale.Language
    let target: Locale.Language?
    let prompt: String
    let done: (Error?) -> Void
    @State private var configuration: TranslationSession.Configuration?

    var body: some View {
        Text(prompt)
            .multilineTextAlignment(.center)
            .padding(24)
            .frame(width: 420, height: 140)
            .translationTask(configuration) { session in
                // Returns once the sheet is gone, whatever was downloaded from it.
                do {
                    try await session.prepareTranslation()
                    done(nil)
                } catch {
                    done(error)
                }
            }
            .task {
                configuration = if #available(macOS 26.4, *) {
                    .init(source: source, target: target, preferredStrategy: .lowLatency)
                } else {
                    .init(source: source, target: target)
                }
            }
    }
}

private final class Closing: NSObject, NSWindowDelegate, NSApplicationDelegate {
    let done: () -> Void
    init(done: @escaping () -> Void) { self.done = done }
    func windowWillClose(_ notification: Notification) { done() }
    // Quitting is one more way of closing the window, and the answer is still owed.
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        done()
        return .terminateCancel
    }
}

/// Asks the system to download the pair's languages and returns when it is done with us,
/// saying whether it put its sheet up. It does not when the languages are installed or on
/// their way, and that is the only sign of a download in progress the system gives.
/// `instead`, when given, is run in place of showing the sheet: the caller only asked.
/// Without a `target` the system picks one from the person's languages.
func download(source: Locale.Language, target: Locale.Language?, title: String, prompt: String, instead: (() -> Never)? = nil) async throws -> Bool {
    var prompted = false
    // A request the system refused outright showed no sheet either, and is not a download.
    var refused: Error?
    await withCheckedContinuation { (finished: CheckedContinuation<Void, Never>) in
        // As a run loop block, not a main queue one: the application's own loop runs
        // inside it, and the main queue is not drained from within one of its own blocks.
        CFRunLoopPerformBlock(CFRunLoopGetMain(), CFRunLoopMode.commonModes.rawValue) {
            MainActor.assumeIsolated {
                let app = NSApplication.shared
                // No Dock icon: to the user this window belongs to the app that asked. Only
                // asking must not take the foreground from whatever the user is in, which a
                // window ordered in does to it under any policy but the one that forbids it.
                app.setActivationPolicy(instead == nil ? .accessory : .prohibited)
                var pending: CheckedContinuation<Void, Never>? = finished
                var window: NSWindow?
                let done = { (error: Error?) in
                    guard let finished = pending else { return }
                    pending = nil
                    refused = error
                    window?.delegate = nil
                    window?.close()
                    finished.resume()
                    app.stop(nil)
                    // `stop` only takes effect once another event has been handled.
                    app.postEvent(NSEvent.otherEvent(with: .applicationDefined, location: .zero, modifierFlags: [], timestamp: 0, windowNumber: 0, context: nil, subtype: 0, data1: 0, data2: 0)!, atStart: true)
                }
                let closing = Closing(done: { done(nil) })
                let made = NSWindow(contentRect: .init(x: 0, y: 0, width: 420, height: 140), styleMask: [.titled, .closable], backing: .buffered, defer: false)
                made.title = title
                made.isReleasedWhenClosed = false
                made.contentView = NSHostingView(rootView: Prompt(source: source, target: target, prompt: prompt, done: done))
                made.delegate = closing
                app.delegate = closing
                // Unseen until the system has something to show on it.
                made.alphaValue = 0
                _ = NotificationCenter.default.addObserver(forName: NSWindow.willBeginSheetNotification, object: made, queue: .main) { _ in
                    instead?()
                    prompted = true
                    MainActor.assumeIsolated { made.alphaValue = 1 }
                }
                made.center()
                window = made
                // The system answers only for a window that is on the screen.
                made.orderFrontRegardless()
                if instead == nil {
                    // A process started in the background is not handed the foreground for
                    // the asking, so the window goes above the others whoever is active.
                    made.level = .floating
                    made.makeKey()
                    app.activate()
                }
                app.run()
                withExtendedLifetime(closing) {}
            }
        }
        CFRunLoopWakeUp(CFRunLoopGetMain())
    }
    if let refused, !prompted { throw refused }
    return prompted
}
