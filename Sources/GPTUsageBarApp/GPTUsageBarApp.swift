import AppKit
import SwiftUI

@main
struct GPTUsageBarApp: App {
    @StateObject private var configStore = ConfigStore()
    @StateObject private var usageStore: UsageStore
    @StateObject private var webhookStore: WebhookStore
    @StateObject private var audioReceiver: LANAudioReceiver
    @StateObject private var calendarStore: CalendarStore
    @StateObject private var runner: RunCat

    init() {
        let configStore = ConfigStore()
        _configStore = StateObject(wrappedValue: configStore)
        let usageStore = UsageStore(configStore: configStore)
        _usageStore = StateObject(wrappedValue: usageStore)
        _runner = StateObject(wrappedValue: RunCat(config: configStore, usage: usageStore))
        _webhookStore = StateObject(wrappedValue: WebhookStore(configStore: configStore))
        _audioReceiver = StateObject(wrappedValue: LANAudioReceiver(configStore: configStore))
        _calendarStore = StateObject(wrappedValue: CalendarStore(appSupportDirectory: configStore.appSupportDirectory))
        NSApplication.shared.setActivationPolicy(.accessory)
    }

    var body: some Scene {
        MenuBarExtra {
            MenuBarView()
                .environmentObject(configStore)
                .environmentObject(usageStore)
                .environmentObject(webhookStore)
                .environmentObject(audioReceiver)
                .environmentObject(calendarStore)
        } label: {
            StatusBarLabelView()
                .environmentObject(runner)
                .environmentObject(configStore)
                .environmentObject(usageStore)
                .environmentObject(calendarStore)
        }
        .menuBarExtraStyle(.window)

        Settings {
            SettingsView()
                .environmentObject(configStore)
                .environmentObject(usageStore)
                .environmentObject(webhookStore)
        }
    }
}

private struct StatusBarLabelView: View {
    @EnvironmentObject private var runner: RunCat
    @Environment(\.colorScheme) private var colorScheme
    @EnvironmentObject private var configStore: ConfigStore
    @EnvironmentObject private var usageStore: UsageStore
    @EnvironmentObject private var calendarStore: CalendarStore

    var body: some View {
        let limit = configStore.config.effectiveStatusBarAccountLimit
        let items = usageStore.statusUsageItems(limit: limit)
        let hiddenCount = usageStore.hiddenStatusRingCount(limit: limit)
        let date = CalendarDateInfo.statusDate(calendarStore.today)
        let extra = items.isEmpty ? "GPT" : hiddenCount > 0 ? "+\(hiddenCount)" : ""
        Image(nsImage: StatusBarRenderer.render(items: items, extra: extra, date: date,
                                                frame: runner.frame, dark: colorScheme == .dark))
            .interpolation(.high)
            .accessibilityLabel("\(extra) \(date)")
    }
}

@MainActor
private enum StatusBarRenderer {
    private static var lastItems: [StatusUsageItem] = []
    private static var lastDate = ""
    private static var lastExtra = ""
    private static var lastDark = false
    private static var cache: [Int: NSImage] = [:]

    static func render(items: [StatusUsageItem], extra: String, date: String, frame: Int?, dark: Bool) -> NSImage {
        if items != lastItems || dark != lastDark || date != lastDate || extra != lastExtra {
            lastDate = date
            lastExtra = extra
            lastItems = items
            lastDark = dark
            cache.removeAll()
        }
        let key = frame ?? -1
        if let cached = cache[key] { return cached }
        let catWidth: CGFloat = frame == nil ? 0 : 30
        let ink = dark ? NSColor.white : .black
        func label(_ text: String, size: CGFloat) -> NSAttributedString {
            NSAttributedString(string: text, attributes: [
                .font: NSFont.systemFont(ofSize: size, weight: .semibold), .foregroundColor: ink
            ])
        }
        let suffix = label(extra, size: items.isEmpty ? 12 : 10)
        let day = label(date, size: 13)
        let ringSize: CGFloat = 18
        let spacing: CGFloat = 4
        let width = (ringSize * CGFloat(items.count)) + (spacing * CGFloat(max(items.count - 1, 0)))
        let suffixX = width + (width > 0 && !extra.isEmpty ? 5 : 0)
        let dateX = suffixX + ceil(suffix.size().width) + 14
        let dateEnd = dateX + ceil(day.size().width)
        let size = NSSize(width: dateEnd + (frame == nil ? 0 : 6 + catWidth), height: ringSize)
        let image = NSImage(size: size)

        image.lockFocus()
        defer { image.unlockFocus() }

        NSGraphicsContext.current?.imageInterpolation = .high
        NSColor.clear.setFill()
        NSBezierPath(rect: NSRect(origin: .zero, size: size)).fill()

        suffix.draw(at: NSPoint(x: suffixX, y: floor((ringSize - suffix.size().height) / 2)))
        day.draw(at: NSPoint(x: dateX, y: floor((ringSize - day.size().height) / 2)))
        if let frame, let sprite = RunCat.sprite {
            let target = NSRect(x: dateEnd + 6, y: 0, width: catWidth, height: ringSize)
            let source = NSRect(x: CGFloat(frame) * 72, y: 0, width: 72, height: 44)
            sprite.draw(in: target, from: source, operation: .sourceOver, fraction: 1)
            if !dark {
                NSColor.black.setFill()
                target.fill(using: .sourceAtop)
            }
        }
        for (index, item) in items.enumerated() {
            let originX = CGFloat(index) * (ringSize + spacing)
            drawRing(item: item, in: NSRect(x: originX, y: 0, width: ringSize, height: ringSize))
        }

        image.isTemplate = false
        cache[key] = image
        return image
    }

    private static func drawRing(item: StatusUsageItem, in rect: NSRect) {
        let remaining = item.utilization.map(UsageWindow.remainingPercent(for:))
        let progress = CGFloat(remaining ?? 0) / 100
        let color = ringColor(for: item)
        let center = CGPoint(x: rect.midX, y: rect.midY)
        let radius = rect.width / 2 - 1.8
        let lineWidth: CGFloat = 3.2
        let startAngle: CGFloat = 90
        let progressEndAngle = startAngle - (360 * progress)

        let trackPath = NSBezierPath()
        trackPath.lineWidth = lineWidth
        trackPath.lineCapStyle = .round
        trackPath.appendArc(withCenter: center, radius: radius, startAngle: 0, endAngle: 360)
        NSColor.white.withAlphaComponent(0.22).setStroke()
        trackPath.stroke()

        if progress > 0 {
            let progressPath = NSBezierPath()
            progressPath.lineWidth = lineWidth
            progressPath.lineCapStyle = .round
            if progress == 1 {
                progressPath.appendOval(in: NSRect(x: center.x - radius, y: center.y - radius, width: 2 * radius, height: 2 * radius))
            } else {
                progressPath.appendArc(withCenter: center, radius: radius, startAngle: startAngle, endAngle: progressEndAngle, clockwise: true)
            }
            color.setStroke()
            progressPath.stroke()
        }

        let text = remaining.map(String.init) ?? "--"
        let paragraph = NSMutableParagraphStyle()
        paragraph.alignment = .center
        let attributes: [NSAttributedString.Key: Any] = [
            .font: NSFont.monospacedDigitSystemFont(ofSize: 7.5, weight: .bold),
            .foregroundColor: progress == 0 && (remaining == 0 || item.hasError) ? color : NSColor.white,
            .paragraphStyle: paragraph,
        ]
        let textRect = NSRect(x: rect.minX, y: rect.midY - 4.8, width: rect.width, height: 10)
        (text as NSString).draw(in: textRect, withAttributes: attributes)
    }

    private static func ringColor(for item: StatusUsageItem) -> NSColor {
        if item.hasError {
            return NSColor(calibratedRed: 0.95, green: 0.30, blue: 0.30, alpha: 1)
        }
        if (item.utilization ?? 0) >= 90 {
            return NSColor(calibratedRed: 0.96, green: 0.70, blue: 0.12, alpha: 1)
        }
        switch item.window {
        case .fiveHour:
            return NSColor(calibratedRed: 0.15, green: 0.53, blue: 0.95, alpha: 1)
        case .sevenDay:
            return NSColor(calibratedRed: 0.18, green: 0.84, blue: 0.33, alpha: 1)
        }
    }
}

private struct SettingsView: View {
    @EnvironmentObject private var configStore: ConfigStore
    @EnvironmentObject private var usageStore: UsageStore
    @EnvironmentObject private var webhookStore: WebhookStore

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("GPT Usage Bar")
                .font(.title2)
            Text("账号配置保存在：\(configStore.configFileURL.path)")
                .font(.callout)
                .foregroundStyle(.secondary)
                .textSelection(.enabled)

            Text("Webhook：\(webhookStore.endpointSummary)")
                .font(.callout)
                .foregroundStyle(.secondary)
                .textSelection(.enabled)

            HStack {
                Button("打开配置文件") {
                    configStore.openConfigInEditor()
                }
                Button("重新加载并刷新") {
                    Task { await usageStore.reloadConfiguration() }
                }
            }

            Spacer()
        }
        .padding(20)
        .frame(width: 560, height: 220)
    }
}
