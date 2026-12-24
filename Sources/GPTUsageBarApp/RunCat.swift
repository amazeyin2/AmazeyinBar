import AppKit
import Combine
import Darwin

@MainActor
final class RunCat: ObservableObject {
    static let sprite: NSImage? = {
        let source = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent().appendingPathComponent("Assets/RunCat.png")
        let url = Bundle.main.url(forResource: "RunCat", withExtension: "png") ?? source
        return NSImage(contentsOf: url)
    }()

    @Published private(set) var frame: Int?
    private var subscription: AnyCancellable?
    private var animation: Task<Void, Never>?

    init(config: ConfigStore, usage: UsageStore) {
        subscription = config.$config.map { $0.showRunCat ?? true }
            .combineLatest(usage.$isScreenLocked)
            .map { $0 && !$1 }
            .removeDuplicates()
            .sink { [weak self] enabled in
                self?.setRunning(enabled)
            }
    }

    deinit { animation?.cancel() }

    private func setRunning(_ enabled: Bool) {
        animation?.cancel()
        guard enabled, Self.sprite != nil else { frame = nil; return }
        frame = 0
        animation = Task { [weak self] in
            var sampler = LoadSampler()
            var load = 0.1
            var nextSample = ContinuousClock.now
            while !Task.isCancelled {
                if ContinuousClock.now >= nextSample {
                    load += 0.4 * (sampler.sample() - load)
                    nextSample = .now.advanced(by: .seconds(1))
                }
                do { try await Task.sleep(for: .seconds(1 / (2.4 + 12 * load))) }
                catch { return }
                guard !Task.isCancelled, let self else { return }
                self.frame = ((self.frame ?? 0) + 1) % 5
            }
        }
    }
}

struct LoadSampler {
    private var previous: host_cpu_load_info?
    private(set) var system: Double?
    private(set) var user: Double?
    var utilization: Double? {
        guard let system, let user else { return nil }
        return system + user
    }
    private(set) var appBytes = 0.0
    private(set) var wiredBytes = 0.0
    private(set) var compressedBytes = 0.0
    private(set) var pressure: Int32 = 0
    private(set) var memoryFraction: Double?

    mutating func sample() -> Double {
        var ticks = host_cpu_load_info()
        var count = mach_msg_type_number_t(MemoryLayout.size(ofValue: ticks) / MemoryLayout<integer_t>.size)
        let host = mach_host_self()
        defer { mach_port_deallocate(mach_task_self_, host) }
        let result = withUnsafeMutablePointer(to: &ticks) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
                host_statistics(host, HOST_CPU_LOAD_INFO, $0, &count)
            }
        }
        if result == KERN_SUCCESS {
            if let previous {
                let a = ticks.cpu_ticks, b = previous.cpu_ticks
                let busy = Double(a.0 &- b.0) + Double(a.1 &- b.1) + Double(a.3 &- b.3)
                let total = busy + Double(a.2 &- b.2)
                if total > 0 {
                    system = Double(a.1 &- b.1) / total
                    user = (Double(a.0 &- b.0) + Double(a.3 &- b.3)) / total
                }
            }
            previous = ticks
        }

        var memory = vm_statistics64()
        var size = mach_msg_type_number_t(MemoryLayout.size(ofValue: memory) / MemoryLayout<integer_t>.size)
        let status = withUnsafeMutablePointer(to: &memory) {
            $0.withMemoryRebound(to: integer_t.self, capacity: Int(size)) {
                host_statistics64(host, HOST_VM_INFO64, $0, &size)
            }
        }
        if status == KERN_SUCCESS {
            let page = Double(getpagesize())
            appBytes = max(0, Double(memory.internal_page_count) - Double(memory.purgeable_count)) * page
            wiredBytes = Double(memory.wire_count) * page
            compressedBytes = Double(memory.compressor_page_count) * page
            memoryFraction = (appBytes + wiredBytes + compressedBytes) / Double(ProcessInfo.processInfo.physicalMemory)
        }
        var length = MemoryLayout.size(ofValue: pressure)
        _ = sysctlbyname("kern.memorystatus_vm_pressure_level", &pressure, &length, nil, 0)
        return Self.combined(cpu: utilization ?? 0.1, memory: memoryFraction ?? 0, pressure: pressure)
    }

    static func combined(cpu: Double, memory: Double, pressure: Int32) -> Double {
        // macOS uses idle RAM for caches. High occupancy alone is not critical pressure.
        let ram = min(1, max(0, (memory - 0.60) / 0.40))
        let boost = pressure >= 4 ? 0.65 : pressure >= 2 ? 0.35 : 0.0
        return min(1, cpu + (1 - cpu) * (0.18 * ram + boost))
    }
}
