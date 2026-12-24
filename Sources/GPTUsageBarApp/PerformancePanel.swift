import SwiftUI
import SystemConfiguration

private struct NetworkReading {
    let device: String
    let ip: String
    let sent: UInt32
    let received: UInt32
    let time = ProcessInfo.processInfo.systemUptime

    static func current() -> Self? {
        guard let global = SCDynamicStoreCopyValue(nil, "State:/Network/Global/IPv4" as CFString) as? [String: Any],
              let device = global["PrimaryInterface"] as? String else { return nil }
        var list: UnsafeMutablePointer<ifaddrs>?
        guard getifaddrs(&list) == 0, let list else { return nil }
        defer { freeifaddrs(list) }
        var ip: String?
        var counters: if_data?
        for ptr in sequence(first: list, next: { $0.pointee.ifa_next }) {
            let item = ptr.pointee
            guard String(cString: item.ifa_name) == device, let address = item.ifa_addr else { continue }
            switch Int32(address.pointee.sa_family) {
            case AF_LINK:
                counters = item.ifa_data?.assumingMemoryBound(to: if_data.self).pointee
            case AF_INET:
                var host = [CChar](repeating: 0, count: Int(NI_MAXHOST))
                if getnameinfo(address, socklen_t(address.pointee.sa_len), &host, socklen_t(host.count), nil, 0, NI_NUMERICHOST) == 0 {
                    ip = String(decoding: host.prefix { $0 != 0 }.map { UInt8(bitPattern: $0) }, as: UTF8.self)
                }
            default: break
            }
        }
        guard let counters, let ip else { return nil }
        return Self(device: device, ip: ip, sent: counters.ifi_obytes, received: counters.ifi_ibytes)
    }

    var name: String {
        let interfaces = SCNetworkInterfaceCopyAll() as? [SCNetworkInterface] ?? []
        guard let match = interfaces.first(where: { SCNetworkInterfaceGetBSDName($0) as String? == device }) else { return device }
        return SCNetworkInterfaceGetLocalizedDisplayName(match) as String? ?? device
    }
}

struct PerformancePanel: View {
    @EnvironmentObject private var usage: UsageStore
    @State private var sample = LoadSampler()
    @State private var history: [Double] = []
    @State private var disk: (used: Double, total: Double)?
    @State private var network: NetworkReading?
    @State private var interface = "检测中"
    @State private var upload = "--"
    @State private var download = "--"

    var body: some View {
        VStack(spacing: 10) {
            section("cpu", "CPU：\(percent(sample.utilization))") {
                Text("系统：\(percent(sample.system))")
                Text("用户：\(percent(sample.user))")
                Text("闲置：\(percent(sample.utilization.map { 1 - $0 }))")
                Canvas { context, size in
                    var path = Path()
                    path.move(to: CGPoint(x: 0, y: size.height))
                    for (index, value) in history.enumerated() {
                        path.addLine(to: CGPoint(x: size.width * Double(60 - history.count + index) / 59,
                                                 y: size.height * (1 - value)))
                    }
                    path.addLine(to: CGPoint(x: size.width, y: size.height))
                    context.fill(path, with: .color(.blue))
                    context.stroke(path, with: .color(.blue), lineWidth: 1)
                }
                .frame(height: 24)
                .help("最近 60 秒的 CPU 占用")
            }
            Divider()
            section("memorychip", "内存：\(percent(sample.memoryFraction))") {
                Text("压力：\(pressure)")
                Text("App 内存：\(bytes(sample.appBytes))")
                Text("联动内存：\(bytes(sample.wiredBytes))")
                Text("被压缩：\(bytes(sample.compressedBytes))")
            }
            Divider()
            section("internaldrive", "存储：\(percent(disk.map { $0.used / $0.total })) 已使用") {
                if let disk {
                    Text("\(bytes(disk.used, precision: 2)) / \(bytes(disk.total, precision: 2))")
                    ProgressView(value: disk.used, total: disk.total).tint(.blue)
                } else { Text("未取得磁盘信息") }
            }
            Divider()
            section("network", "网络：\(interface)") {
                Text("本地 IP：\(network?.ip ?? "--")").textSelection(.enabled)
                Text("上传：\(upload)")
                Text("下载：\(download)")
            }
        }
        .monospacedDigit()
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .foregroundStyle(Color(red: 0.24, green: 0.25, blue: 0.26))
        .task(id: usage.isScreenLocked) {
            guard !usage.isScreenLocked else { return }
            var sampler = LoadSampler()
            history = []
            network = nil
            var tick = 0
            while !Task.isCancelled {
                _ = sampler.sample()
                sample = sampler
                if let cpu = sampler.utilization {
                    history = Array((history + [cpu]).suffix(60))
                }
                if tick % 10 == 0 { readDisk() }
                readNetwork()
                tick += 1
                do { try await Task.sleep(for: .seconds(1)) } catch { return }
            }
        }
    }

    private func section<Details: View>(_ icon: String, _ title: String,
                                        @ViewBuilder details: () -> Details) -> some View {
        HStack(spacing: 18) {
            Image(systemName: icon).font(.system(size: 27)).frame(width: 42)
            VStack(alignment: .leading, spacing: 5) {
                Text(verbatim: title).font(.system(size: 16, weight: .medium))
                    .lineLimit(1).minimumScaleFactor(0.75)
                VStack(alignment: .leading, spacing: 4) { details() }
                    .font(.system(size: 13)).padding(.leading, 12)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private var pressure: String {
        switch sample.pressure {
        case 1: "正常"
        case 2: "警告"
        case 4: "严重"
        default: "--"
        }
    }

    private func percent(_ value: Double?) -> String {
        value.map { String(format: "%.1f%%", min(1, max(0, $0)) * 100) } ?? "--"
    }

    private func bytes(_ count: Double, precision: Int = 1) -> String {
        count >= 1e12 ? String(format: "%.*f TB", precision, count / 1e12)
                      : String(format: "%.*f GB", precision, count / 1e9)
    }

    private func readDisk() {
        let url = FileManager.default.homeDirectoryForCurrentUser
        guard let info = try? url.resourceValues(forKeys: [.volumeTotalCapacityKey, .volumeAvailableCapacityForImportantUsageKey]),
              let total = info.volumeTotalCapacity, total > 0,
              let available = info.volumeAvailableCapacityForImportantUsage else { disk = nil; return }
        disk = (max(0, Double(total) - Double(available)), Double(total))
    }

    private func readNetwork() {
        let next = NetworkReading.current()
        defer { network = next }
        guard let next, let network, network.device == next.device, network.ip == next.ip,
              next.time > network.time else {
            interface = next?.name ?? "未连接"
            upload = "--"
            download = "--"
            return
        }
        func rate(_ delta: UInt32) -> String {
            let speed = Double(delta) / (next.time - network.time)
            return speed >= 1e6 ? String(format: "%.1f MB/s", speed / 1e6)
                                : String(format: "%.1f KB/s", speed / 1e3)
        }
        upload = rate(next.sent &- network.sent)
        download = rate(next.received &- network.received)
    }
}
