import AppKit
import CryptoKit

@main
@MainActor
struct ClipboardTests {
    static func main() throws {
        try ClipboardTests().testPairingAndReplay()
        try ClipboardTests().testPasteboard()
        print("Clipboard checks passed")
    }

    func require<T>(_ value: T?) throws -> T {
        guard let value else { throw CocoaError(.coderInvalidValue) }
        return value
    }

    func testPairingAndReplay() throws {
        var session = ClipboardSession()
        let key = SymmetricKey(data: try require(Data(base64Encoded: session.pairingCode)))
        let now = Date()
        let timestamp = Int64(now.timeIntervalSince1970 * 1000)
        var plain = withUnsafeBytes(of: timestamp.bigEndian) { Data($0) }
        plain.append(1)
        plain.append(Data("中文\n".utf8))
        let packet = try require(AES.GCM.seal(plain, using: key).combined)
        var other = ClipboardSession()
        precondition(other.accept(packet) == nil)
        precondition(session.accept(packet, now: now.addingTimeInterval(60)) == nil)
        var corrupt = packet
        corrupt[12] ^= 1
        precondition(session.accept(corrupt) == nil)
        guard case .text("中文\n") = session.accept(packet, now: now) else { fatalError() }
        precondition(session.accept(packet, now: now) == nil)
    }

    func testPasteboard() throws {
        let board = NSPasteboard.withUniqueName()
        defer { board.releaseGlobally() }
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
        defer { try? FileManager.default.removeItem(at: root) }
        let text = try require(ClipboardContent(type: 1, bytes: Data("  测试\n".utf8)))
        guard try text.write(to: board, downloads: root) else { fatalError() }
        precondition(board.string(forType: .string) == "  测试\n")
        let rep = try require(NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 8, pixelsHigh: 6,
            bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
            colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0))
        let png = try require(rep.representation(using: .png, properties: [:]))
        let image = try require(ClipboardContent(type: 2, bytes: png))
        guard try image.write(to: board, downloads: root) else { fatalError() }
        precondition(board.data(forType: .png) == png)
        precondition(NSImage(pasteboard: board) != nil)
        precondition(ClipboardContent(type: 2, bytes: Data([0])) == nil)
        func field(_ value: String) -> Data {
            let bytes = Data(value.utf8)
            return withUnsafeBytes(of: UInt32(bytes.count).bigEndian) { Data($0) } + bytes
        }
        precondition(ClipboardContent(type: 3, bytes: field("../file") + field("bad")) == nil)
        let files = try require(ClipboardContent(type: 3, bytes:
            field("测试.txt") + field("abc") + field("empty") + field("")))
        guard try files.write(to: board, downloads: root) else { fatalError() }
        let urls = try require(board.readObjects(forClasses: [NSURL.self]) as? [URL])
        precondition(urls.count == 2)
        let values = try urls.map { try Data(contentsOf: $0) }
        precondition(values == [Data("abc".utf8), Data()])
    }
}
