import CryptoKit
import AppKit
import ImageIO

struct ClipboardSession {
    static let maxPacketBytes = 16 * 1024 * 1024 + 37
    private let key = SymmetricKey(size: .bits128)
    private var lastTimestamp: Int64 = 0

    var pairingCode: String {
        key.withUnsafeBytes { Data($0).base64EncodedString() }
    }

    // AES-GCM combined format. The authenticated prefix contains Unix milliseconds and type.
    mutating func accept(_ packet: Data, now: Date = .now) -> ClipboardContent? {
        guard packet.count > 37, packet.count <= Self.maxPacketBytes,
              let box = try? AES.GCM.SealedBox(combined: packet),
              let data = try? AES.GCM.open(box, using: key) else { return nil }
        let timestamp = data.prefix(8).reduce(Int64(0)) { ($0 << 8) | Int64($1) }
        let current = Int64(now.timeIntervalSince1970 * 1000)
        guard timestamp > lastTimestamp, timestamp >= current - 30000, timestamp <= current + 30000,
              let content = ClipboardContent(type: data[8], bytes: data.dropFirst(9)) else { return nil }
        lastTimestamp = timestamp
        return content
    }
}

enum ClipboardContent {
    case text(String)
    case image(Data)
    case files([(String, Data)])

    init?(type: UInt8, bytes: Data) {
        guard !bytes.isEmpty else { return nil }
        switch type {
        case 1:
            guard let text = String(data: bytes, encoding: .utf8), !text.contains("\0") else { return nil }
            self = .text(text)
        case 2:
            guard let source = CGImageSourceCreateWithData(bytes as CFData, nil),
                  CGImageSourceGetType(source) as String? == "public.png",
                  let info = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
                  let w = info[kCGImagePropertyPixelWidth] as? Int,
                  let h = info[kCGImagePropertyPixelHeight] as? Int,
                  h > 0, w > 0, w <= 32_000_000 / h,
                  CGImageSourceGetStatus(source) == .statusComplete else { return nil }
            self = .image(bytes)
        case 3:
            var rest = bytes
            var entries: [(String, Data)] = []
            var names = Set<String>()
            while !rest.isEmpty {
                guard entries.count < 32, let raw = Self.field(&rest), raw.count <= 255,
                      let name = String(data: raw, encoding: .utf8), !name.isEmpty,
                      !name.hasPrefix("."), !name.contains(where: { "/\\:".contains($0) || $0.isNewline }),
                      !name.contains("\0"), names.insert(name.lowercased()).inserted,
                      let data = Self.field(&rest) else { return nil }
                entries.append((name, data))
            }
            self = .files(entries)
        default: return nil
        }
    }

    private static func field(_ rest: inout Data) -> Data? {
        guard rest.count >= 4 else { return nil }
        let n = rest.prefix(4).reduce(0) { ($0 << 8) | Int($1) }
        rest = rest.dropFirst(4)
        guard n <= rest.count else { return nil }
        defer { rest = rest.dropFirst(n) }
        return rest.prefix(n)
    }

    @MainActor
    func write(to board: NSPasteboard, downloads: URL) throws -> Bool {
        switch self {
        case .text(let value):
            board.clearContents()
            return board.setString(value, forType: .string)
        case .image(let png):
            board.clearContents()
            return board.setData(png, forType: .png)
        case .files(let entries):
            let directory = downloads.appendingPathComponent("AmazeyinBar-" + UUID().uuidString)
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false,
                                                    attributes: [.posixPermissions: 0o700])
            var success = false
            defer { if !success { try? FileManager.default.removeItem(at: directory) } }
            var urls: [NSURL] = []
            for (name, data) in entries {
                let url = directory.appendingPathComponent(name)
                try data.write(to: url, options: .withoutOverwriting)
                let quarantine = "0081;" + String(Int(Date.now.timeIntervalSince1970), radix: 16) + ";AmazeyinBar;"
                guard setxattr(url.path, "com.apple.quarantine", quarantine, quarantine.utf8.count, 0, 0) == 0 else {
                    throw CocoaError(.fileWriteUnknown)
                }
                urls.append(url as NSURL)
            }
            board.clearContents()
            success = board.writeObjects(urls)
            return success
        }
    }
}
