import Foundation
import Testing
@testable import EngineCore

private func frame(_ kind: UInt8, _ payload: [UInt8]) -> Data {
    let length = UInt32(payload.count)
    return Data([kind] + (0..<4).map { UInt8(length >> (8 * $0) & 0xff) } + payload)
}

@Test func framesSurviveAnyChunking() throws {
    let stream = frame(1, Array("{}".utf8)) + frame(2, [1, 2, 3, 4]) + frame(2, [])
    for size in [1, 2, 5, 7, stream.count] {
        var parser = FrameParser()
        var frames: [Frame] = []
        var offset = 0
        while offset < stream.count {
            let end = min(offset + size, stream.count)
            frames += try parser.feed(stream.subdata(in: offset..<end))
            offset = end
        }
        #expect(frames == [.control(Data("{}".utf8)), .audio(Data([1, 2, 3, 4])), .audio(Data())])
    }
}

@Test func aForeignStreamIsRefused() {
    var parser = FrameParser()
    #expect(throws: FramingError.self) { try parser.feed(frame(9, [0])) }
    var other = FrameParser()
    #expect(throws: FramingError.self) { try other.feed(Data([2, 0xff, 0xff, 0xff, 0x7f])) }
}

@Test func catalogCodesMapToSystemNames() {
    #expect(Languages.speech("zh") == "zh-CN")
    #expect(Languages.speech("yue") == "yue-HK")
    #expect(Languages.speech("en") == "en-US")
    #expect(Languages.speech("pt") == "pt-BR")
    #expect(Languages.speech("en-GB") == "en-GB")
    #expect(Languages.translation("zh") == "zh-Hans")
    #expect(Languages.translation("ja") == "ja")
}

@Test func onlyMeasuredRecognisersAreCut() {
    #expect(cuts(model: .speech, language: "en") == "never")
    #expect(cuts(model: .speech, language: "ja") == "never")
    #expect(cuts(model: .speech, language: "zh") == "pauses")
    #expect(cuts(model: .dictation, language: "en") == "pauses")
}

@Test func spacesBeforeFullWidthPunctuationGo() {
    #expect(tidy("大家好 ，我们开始 。") == "大家好，我们开始。")
    #expect(tidy("准备好了吗 ？已经") == "准备好了吗？已经")
    #expect(tidy("1932年 11月开业。") == "1932年 11月开业。")
    #expect(tidy("Hello, world.") == "Hello, world.")
}
