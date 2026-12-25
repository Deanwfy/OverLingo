import Foundation

/// One message from the app: a 1-byte type, a 4-byte little-endian length, the payload.
public enum Frame: Equatable {
    case control(Data)
    case audio(Data)
}

public enum FramingError: Error {
    case unknownType(UInt8)
    case tooLong(Int)
}

/// Cuts a byte stream back into frames, however the pipe happened to chunk it.
public struct FrameParser {
    /// No message comes near this; a length beyond it means the stream is not ours.
    static let limit = 1 << 20
    private var buffer = Data()

    public init() {}

    public mutating func feed(_ data: Data) throws -> [Frame] {
        buffer.append(data)
        var frames: [Frame] = []
        var offset = buffer.startIndex
        while buffer.endIndex - offset >= 5 {
            let kind = buffer[offset]
            let length = (1...4).reduce(0) { $0 | Int(buffer[offset + $1]) << (8 * ($1 - 1)) }
            guard length <= Self.limit else { throw FramingError.tooLong(length) }
            guard buffer.endIndex - offset - 5 >= length else { break }
            let payload = buffer.subdata(in: offset + 5..<offset + 5 + length)
            switch kind {
            case 1: frames.append(.control(payload))
            case 2: frames.append(.audio(payload))
            default: throw FramingError.unknownType(kind)
            }
            offset += 5 + length
        }
        buffer.removeSubrange(buffer.startIndex..<offset)
        return frames
    }
}
