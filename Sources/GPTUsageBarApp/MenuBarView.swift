import AppKit
import ServiceManagement
import SwiftUI

private let menuBackgroundColor = Color(red: 0.93, green: 0.925, blue: 0.90)

struct MenuBarView: View {
    @EnvironmentObject private var configStore: ConfigStore
    @EnvironmentObject private var usageStore: UsageStore
    @EnvironmentObject private var webhookStore: WebhookStore
    @EnvironmentObject private var audioReceiver: LANAudioReceiver
    @EnvironmentObject private var calendarStore: CalendarStore
    @State private var configurationError: String?
    @State private var launchAtLoginStatus = SMAppService.mainApp.status
    @State private var launchAtLoginError: String?
    @State private var selectedPane: MenuPane = .calendar

    private enum MenuPane: String {
        case calendar = "日历"
        case performance = "性能"
        case settings = "设置"
    }

    private var accountPanelHeight: CGFloat {
        if usageStore.accountStates.isEmpty { return 44 }
        return min(CGFloat(usageStore.accountStates.count) * 85, 170)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            ScrollView { accountSections }
            .frame(height: accountPanelHeight)
            .padding(.horizontal, 6)
            .background(
                RoundedRectangle(cornerRadius: 18, style: .continuous)
                    .fill(menuBackgroundColor)
            )
            .compositingGroup()

            Picker("面板", selection: $selectedPane) {
                Text("日历").tag(MenuPane.calendar)
                Text("性能").tag(MenuPane.performance)
                Text("设置").tag(MenuPane.settings)
            }
            .pickerStyle(.segmented)
            .labelsHidden()

            switch selectedPane {
            case .calendar:
                CalendarPanelView()
            case .performance:
                PerformancePanel()
            case .settings:
                VStack(alignment: .leading, spacing: 6) {
                    CalendarSettingsControls()
                    Divider()
                    settingsControls
                    Divider()
                    shortcuts
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }

            if usageStore.isRefreshing || usageStore.isImporting || usageStore.lastError != nil
                || usageStore.lastImportMessage != nil || webhookStore.lastNotificationSummary != nil
                || configurationError != nil {
                Divider()
                statusMessages
            }
            Divider()
            HoverActionButton("退出", icon: "power", isDestructive: true) {
                NSApplication.shared.terminate(nil)
            }
        }
        .padding(.horizontal, 12)
        .padding(.top, 4)
        .padding(.bottom, 12)
        .frame(width: 360)
        .background(menuBackgroundColor)
        .onAppear {
            launchAtLoginStatus = SMAppService.mainApp.status
            Task { await calendarStore.openCalendar(showEvents: configStore.config.calendarDisplay?.systemEvents ?? true) }
        }
        .onChange(of: selectedPane) { _, pane in
            if pane == .calendar {
                Task { await calendarStore.openCalendar(showEvents: configStore.config.calendarDisplay?.systemEvents ?? true) }
            }
        }
    }

    private var accountSections: some View {
        VStack(alignment: .leading, spacing: 8) {
                if usageStore.accountStates.isEmpty {
                    HStack(spacing: 8) {
                        Image(systemName: "exclamationmark.triangle.fill")
                            .foregroundStyle(.orange)
                        Text("还没有启用账号，请先编辑配置文件。")
                            .font(.caption.weight(.medium))
                            .foregroundStyle(.primary)
                    }
                        .padding(10)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(menuBackgroundColor, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
                } else {
                    VStack(spacing: 6) {
                        ForEach(Array(usageStore.accountStates.enumerated()), id: \.element.id) { index, state in
                            AccountSection(state: state)
                            if index < usageStore.accountStates.count - 1 {
                                Divider()
                                    .overlay(Color.gray)
                            }
                        }
                    }
                }
        }
    }

    private var statusMessages: some View {
        VStack(alignment: .leading, spacing: 10) {
            if usageStore.isRefreshing || usageStore.isImporting {
                HStack(spacing: 6) {
                    ProgressView()
                        .controlSize(.small)
                    Text("同步数据中...")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                }
            }

            if let lastError = usageStore.lastError {
                StatusRow(
                    icon: "exclamationmark.octagon.fill",
                    title: "错误",
                    value: lastError,
                    statusColor: .red
                )
            }

            if let lastImportMessage = usageStore.lastImportMessage {
                StatusRow(
                    icon: "arrow.down.doc.fill",
                    title: "导入",
                    value: lastImportMessage,
                    statusColor: .blue
                )
            }

            if let lastNotification = webhookStore.lastNotificationSummary {
                StatusRow(
                    icon: "bell.fill",
                    title: "最近通知",
                    value: lastNotification,
                    statusColor: .orange,
                    maxContentHeight: 120
                )
            }

            if let configurationError {
                StatusRow(
                    icon: "exclamationmark.triangle.fill",
                    title: "配置",
                    value: configurationError,
                    statusColor: .red
                )
            }
        }
    }

    private var settingsControls: some View {
        VStack(alignment: .leading, spacing: 2) {
            statusBarModePicker
            statusBarAccountLimitPicker
            Toggle(isOn: Binding(
                get: { configStore.config.showRunCat ?? true },
                set: { visible in
                    do {
                        try configStore.setRunCatVisible(visible)
                        configurationError = nil
                    } catch {
                        configurationError = "保存跑猫设置失败：\(error.localizedDescription)"
                    }
                }
            )) {
                HStack(spacing: 8) {
                    Image(systemName: "cat.fill").frame(width: 16)
                    Text("显示跑猫").font(.body.weight(.medium))
                    Spacer(minLength: 0)
                    Text("跟随 CPU 和内存负载").font(.caption).foregroundStyle(.secondary)
                }
                .padding(.vertical, 2)
            }
            .toggleStyle(.switch)

            launchAtLoginToggle
            Divider().padding(.vertical, 4)
            Toggle(isOn: Binding(
                get: { configStore.config.notificationsAllowed },
                set: { allowed in
                    do {
                        try configStore.setNotificationsAllowed(allowed)
                        configurationError = nil
                    } catch {
                        configurationError = "保存通知设置失败：\(error.localizedDescription)"
                    }
                }
            )) {
                HStack(spacing: 8) {
                    Image(systemName: "bell.fill").frame(width: 16)
                    Text("允许通知").font(.body.weight(.medium))
                    Spacer(minLength: 0)
                }
            }
            .toggleStyle(.switch)
            .help("关闭后不发送系统通知，仍保留最近通知")
            lockRequestsToggle
            audioReceivingToggle
            HStack(spacing: 8) {
                Image(systemName: "doc.on.clipboard").frame(width: 16)
                Text("接收剪贴板").font(.body.weight(.medium))
                Spacer(minLength: 0)
                if let session = webhookStore.clipboardSession {
                    Button("复制配对码") {
                        let board = NSPasteboard.general
                        board.clearContents()
                        board.setString(session.pairingCode, forType: .string)
                    }
                    .buttonStyle(.borderless)
                } else if configStore.config.webhook?.enabled != true {
                    Text("需启用 Webhook")
                        .font(.caption).foregroundStyle(.secondary)
                }
                Toggle("接收剪贴板", isOn: Binding(
                    get: { webhookStore.clipboardSession != nil },
                    set: { webhookStore.setClipboardReceiving($0) }
                )).labelsHidden().toggleStyle(.switch)
            }
            .padding(.vertical, 2)
            .disabled(configStore.config.webhook?.enabled != true)
        }
        .padding(.horizontal, 8)
    }

    private var shortcuts: some View {
        VStack(spacing: 5) {
            HStack(spacing: 5) {
                HoverActionButton("cURL 导入", icon: "doc.on.clipboard") {
                    Task { await usageStore.importFromClipboardCurl() }
                }
                .disabled(usageStore.isImporting)
                .help("从剪贴板 cURL 导入 ChatGPT 账号")
                HoverActionButton("Chrome 导入", icon: "globe") {
                    Task { await usageStore.importFromChrome() }
                }
                .disabled(usageStore.isImporting)
                .help("从当前 Chrome 页面导入账号")
                HoverActionButton("Sub2API 导入", icon: "key.fill") {
                    Sub2APIImportWindowController.shared.show { baseURL, apiKey in
                        Task { await usageStore.importFromSub2API(baseURL: baseURL, apiKey: apiKey) }
                    }
                }
                .disabled(usageStore.isImporting)
                .help("通过 Sub2API API Key 导入账号")
            }
            HStack(spacing: 5) {
                HoverActionButton("打开配置", icon: "doc.text") {
                    configStore.openConfigInEditor()
                }
                .help("打开配置文件")
                HoverActionButton("配置目录", icon: "folder") {
                    configStore.revealSupportFolder()
                }
                .help("在 Finder 中显示配置")
                HoverActionButton("重载配置", icon: "gearshape") {
                    Task { await usageStore.reloadConfiguration() }
                }
                .help("重新加载配置")
            }
            HStack(spacing: 5) {
                HoverActionButton("立即刷新", icon: "arrow.clockwise") {
                    Task { await usageStore.refresh(forceReloadConfig: true) }
                }
                HoverActionButton("复制示例", icon: "terminal") {
                    webhookStore.copySampleCurl()
                }
                .help("复制 webhook curl 示例")
                HoverActionButton("测试通知", icon: "paperplane") {
                    Task { await webhookStore.sendTestNotification() }
                }
                .disabled(!configStore.config.notificationsAllowed)
                .help("发送本机测试通知")
            }
        }
    }

    private var launchAtLoginToggle: some View {
        VStack(alignment: .leading, spacing: 3) {
            Toggle(isOn: Binding(
                get: { launchAtLoginStatus == .enabled || launchAtLoginStatus == .requiresApproval },
                set: { updateLaunchAtLogin(enabled: $0) }
            )) {
                HStack(spacing: 8) {
                    Image(systemName: "power")
                        .font(.system(size: 12, weight: .medium))
                        .frame(width: 16)
                        .foregroundStyle(Color(red: 0.32, green: 0.33, blue: 0.30))
                    Text("开机自启")
                        .font(.body.weight(.medium))
                        .foregroundStyle(.black)
                    Spacer(minLength: 0)
                    if launchAtLoginStatus == .requiresApproval {
                        Text("需系统批准")
                            .font(.caption.weight(.medium))
                            .foregroundStyle(.secondary)
                    }
                }
                .padding(.vertical, 2)
            }
            .toggleStyle(.switch)

            if launchAtLoginStatus == .requiresApproval {
                Text("请在系统设置 > 通用 > 登录项与扩展中允许 AmazeyinBar。")
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }
            if let launchAtLoginError {
                Text(launchAtLoginError)
                    .font(.caption2)
                    .foregroundStyle(.red)
            }
        }
    }

    private func updateLaunchAtLogin(enabled: Bool) {
        do {
            if enabled {
                try SMAppService.mainApp.register()
            } else {
                try SMAppService.mainApp.unregister()
            }
            launchAtLoginError = nil
        } catch {
            launchAtLoginError = "更新开机自启失败：\(error.localizedDescription)"
        }
        launchAtLoginStatus = SMAppService.mainApp.status
    }

    private var statusBarModePicker: some View {
        HStack(spacing: 8) {
            Label("状态栏显示模式", systemImage: "menubar.rectangle")
                .font(.body.weight(.medium))
                .foregroundStyle(.black)
                .lineLimit(1)

            Spacer(minLength: 0)

            Picker("状态栏显示模式", selection: Binding(
                get: { configStore.config.titleMode },
                set: { updateTitleMode($0) }
            )) {
                Text("5H").tag(TitleMode.fiveHour)
                Text("7D").tag(TitleMode.sevenDay)
                Text("ALL").tag(TitleMode.compact)
            }
            .labelsHidden()
            .pickerStyle(.segmented)
            .frame(width: 120)
        }
        .padding(.vertical, 2)
    }

    private var statusBarAccountLimitPicker: some View {
        HStack(spacing: 8) {
            Label("状态栏显示账号数", systemImage: "person.2")
                .font(.body.weight(.medium))
                .foregroundStyle(.black)
                .lineLimit(1)

            Spacer(minLength: 0)

            Picker("状态栏显示账号数", selection: Binding(
                get: { configStore.config.effectiveStatusBarAccountLimit },
                set: { updateStatusBarAccountLimit($0) }
            )) {
                ForEach(1...10, id: \.self) { count in
                    Text("\(count) 个").tag(count)
                }
            }
            .labelsHidden()
            .pickerStyle(.menu)
            .frame(width: 80)
        }
        .padding(.vertical, 2)
    }

    private var lockRequestsToggle: some View {
        Toggle(isOn: Binding(
            get: { configStore.config.webhook?.allowsLockRequests ?? false },
            set: { updateLockRequests(allowed: $0) }
        )) {
            HStack(spacing: 8) {
                Image(systemName: "lock.fill")
                    .font(.system(size: 12, weight: .medium))
                    .frame(width: 16)
                    .foregroundStyle(Color(red: 0.32, green: 0.33, blue: 0.30))
                Text("允许远程锁屏请求")
                    .font(.body.weight(.medium))
                    .foregroundStyle(.black)
                Spacer(minLength: 0)
            }
            .padding(.vertical, 2)
            .contentShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        }
        .toggleStyle(.switch)
        .disabled(configStore.config.webhook == nil)
    }

    private func updateLockRequests(allowed: Bool) {
        do {
            try configStore.setLockRequestsAllowed(allowed)
            configurationError = nil
        } catch {
            configurationError = "保存锁屏开关失败：\(error.localizedDescription)"
        }
    }

    private var audioReceivingToggle: some View {
        Toggle(isOn: Binding(
            get: { configStore.config.allowAudioReceiving == true },
            set: { updateAudioReceiving(allowed: $0) }
        )) {
            HStack(spacing: 8) {
                Image(systemName: "speaker.wave.2.fill")
                    .font(.system(size: 12, weight: .medium))
                    .frame(width: 16)
                    .foregroundStyle(Color(red: 0.32, green: 0.33, blue: 0.30))
                Text("允许传音")
                    .font(.body.weight(.medium))
                    .foregroundStyle(.black)
                Spacer(minLength: 0)
                Text(audioReceiver.status)
                    .font(.caption.weight(.medium))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            .padding(.vertical, 2)
            .contentShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        }
        .toggleStyle(.switch)
    }

    private func updateAudioReceiving(allowed: Bool) {
        do {
            try configStore.setAudioReceivingAllowed(allowed)
            configurationError = nil
        } catch {
            configurationError = "保存传音开关失败：\(error.localizedDescription)"
        }
    }

    private func updateTitleMode(_ titleMode: TitleMode) {
        do {
            try configStore.setTitleMode(titleMode)
            configurationError = nil
            Task { await usageStore.reloadConfiguration() }
        } catch {
            configurationError = "保存状态栏显示模式失败：\(error.localizedDescription)"
        }
    }

    private func updateStatusBarAccountLimit(_ limit: Int) {
        do {
            try configStore.setStatusBarAccountLimit(limit)
            configurationError = nil
        } catch {
            configurationError = "保存状态栏显示账号数失败：\(error.localizedDescription)"
        }
    }
}

private struct Sub2APIImportView: View {
    @State private var baseURL = "https://sub.amazeyin.com"
    @State private var apiKey = ""

    let onImport: (String, String) -> Void
    let onCancel: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("导入 Sub2API 账号")
                .font(.title3.weight(.semibold))

            Text("粘贴后台生成的 Admin API Key。密钥仅保存到 macOS 钥匙串，不会写入配置文件。")
                .font(.callout)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)

            VStack(alignment: .leading, spacing: 6) {
                Text("后台地址")
                    .font(.caption.weight(.medium))
                TextField("https://your-sub2api.example", text: $baseURL)
                    .textFieldStyle(.roundedBorder)
            }

            VStack(alignment: .leading, spacing: 6) {
                Text("Admin API Key")
                    .font(.caption.weight(.medium))
                SecureField("admin-...", text: $apiKey)
                    .textFieldStyle(.roundedBorder)
            }

            HStack {
                Button("取消") { onCancel() }
                    .keyboardShortcut(.cancelAction)
                Spacer()
                Button("导入账号") {
                    onImport(baseURL, apiKey)
                    onCancel()
                }
                .keyboardShortcut(.defaultAction)
                .disabled(baseURL.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || apiKey.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        .padding(20)
        .frame(width: 420)
    }
}

@MainActor
private final class Sub2APIImportWindowController {
    static let shared = Sub2APIImportWindowController()

    private var window: NSPanel?

    func show(onImport: @escaping (String, String) -> Void) {
        close()

        let panel = NSPanel(
            contentRect: NSRect(x: 0, y: 0, width: 460, height: 360),
            styleMask: [.titled, .closable],
            backing: .buffered,
            defer: false
        )
        panel.title = "导入 Sub2API 账号"
        panel.isReleasedWhenClosed = false
        panel.center()

        let importView = Sub2APIImportView(
            onImport: onImport,
            onCancel: { [weak self] in self?.close() }
        )
        panel.contentViewController = NSHostingController(rootView: importView)
        window = panel

        NSApp.activate(ignoringOtherApps: true)
        panel.makeKeyAndOrderFront(nil)
    }

    private func close() {
        window?.close()
        window = nil
    }
}

private struct HoverActionButton: View {
    let title: String
    let icon: String
    let isDestructive: Bool
    let action: () -> Void

    @State private var isHovered = false
    @State private var isPressed = false

    init(_ title: String, icon: String, isDestructive: Bool = false, action: @escaping () -> Void) {
        self.title = title
        self.icon = icon
        self.isDestructive = isDestructive
        self.action = action
    }

    var body: some View {
        Button(action: action) {
            HStack(spacing: isDestructive ? 8 : 3) {
                Image(systemName: icon)
                    .font(.system(size: 12, weight: .medium))
                    .frame(width: 16)
                    .foregroundStyle(iconColor)
                Text(title)
                    .font(.body.weight(.medium))
                    .foregroundStyle(foregroundColor)
                    .lineLimit(1)
            }
                .padding(.horizontal, isDestructive ? 8 : 0)
                .padding(.vertical, isDestructive ? 2 : 0)
                .frame(maxWidth: .infinity, minHeight: isDestructive ? nil : 27, alignment: isDestructive ? .leading : .center)
                .background(backgroundColor, in: RoundedRectangle(cornerRadius: 10, style: .continuous))
                .contentShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        }
        .buttonStyle(.plain)
        .onHover { hovering in
            isHovered = hovering
        }
        .simultaneousGesture(
            DragGesture(minimumDistance: 0)
                .onChanged { _ in isPressed = true }
                .onEnded { _ in isPressed = false }
        )
    }

    private var backgroundColor: Color {
        if isPressed {
            return Color(red: 0.27, green: 0.56, blue: 0.93)
        }
        if isHovered {
            return Color(red: 0.34, green: 0.61, blue: 0.95)
        }
        return isDestructive ? .clear : Color(white: 0.92)
    }

    private var foregroundColor: Color {
        if isDestructive {
            return isHovered || isPressed ? .white : .red
        }
        return (isHovered || isPressed) ? .white : .black
    }

    private var iconColor: Color {
        if isHovered || isPressed {
            return .white
        }
        return isDestructive ? .red : Color(red: 0.32, green: 0.33, blue: 0.30)
    }
}

private struct StatusBadge: View {
    let title: String
    let value: String
    let background: Color
    let foreground: Color

    var body: some View {
        HStack(spacing: 4) {
            Text(title)
                .font(.caption2.weight(.bold))
                .textCase(.uppercase)
            Text(value)
                .font(.caption2.weight(.semibold))
                .lineLimit(1)
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 4)
        .background(background, in: Capsule())
        .foregroundStyle(foreground)
    }
}

private struct StatusRow: View {
    let icon: String
    let title: String
    let value: String
    let statusColor: Color
    var maxContentHeight: CGFloat? = nil

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                Image(systemName: icon)
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(statusColor)
                    .frame(width: 14)
                Text(title)
                    .font(.caption2.weight(.bold))
                    .foregroundStyle(.secondary)
            }
            content
                .padding(.leading, 20)
        }
    }

    @ViewBuilder
    private var content: some View {
        if maxContentHeight != nil {
            let summary = value.trimmingCharacters(in: .whitespacesAndNewlines)
            Text(summary.isEmpty ? "收到一条通知" : summary)
                .font(.caption.weight(.medium))
                .foregroundStyle(.black)
                .textSelection(.enabled)
                .lineLimit(3)
                .fixedSize(horizontal: false, vertical: true)
                .frame(maxWidth: .infinity, alignment: .topLeading)
                .padding(6)
                .background(Color(red: 0.88, green: 0.875, blue: 0.84), in: RoundedRectangle(cornerRadius: 6, style: .continuous))
        } else {
            Text(value)
                .font(.caption.weight(.medium))
                .foregroundStyle(.black)
                .textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)
        }
    }
}

private struct AccountSection: View {
    let state: AccountUsageState

    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            if let payload = state.payload {
                compactAccount(payload: payload)
            } else if let errorMessage = state.errorMessage {
                Text(errorMessage)
                    .font(.caption.weight(.medium))
                    .foregroundStyle(.red)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            } else {
                Text("等待首次刷新…")
                    .font(.caption.weight(.medium))
                    .foregroundStyle(.black)
            }
        }
    }

    private func compactAccount(payload: UsagePayload) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            HStack(spacing: 6) {
                Image(systemName: "person.crop.circle")
                    .font(.system(size: 13))
                    .foregroundStyle(Color(red: 0.32, green: 0.33, blue: 0.30))
                Text(state.account.name)
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.black)
                    .lineLimit(1)
            }

            HStack(spacing: 10) {
                metricCard(title: "5H", window: payload.fiveHour, palette: .fiveHour)
                metricCard(title: "7D", window: payload.sevenDay, palette: .sevenDay)
            }
        }
    }

    private func metricCard(title: String, window: UsageWindow, palette: MetricPalette) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .firstTextBaseline, spacing: 5) {
                Image(systemName: title == "5H" ? "clock" : "calendar")
                    .font(.system(size: 13, weight: .semibold))
                Text(title)
                    .font(.system(size: 13, weight: .semibold, design: .monospaced))
                Text("剩余 \(window.remainingPercent)%")
                    .font(.system(size: 13, weight: .semibold, design: .monospaced))
                    .lineLimit(1)
                Spacer(minLength: 0)
            }
            .foregroundStyle(.white)

            Text("重置 \(AppFormatters.dateTime.string(from: window.resetsAt)) · \(AppFormatters.countdownString(seconds: window.remainingSeconds))")
                .font(.caption2)
                .foregroundStyle(.white)
                .lineLimit(1)
                .minimumScaleFactor(0.75)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 12)
        .padding(.vertical, 7)
        .background(palette.gradient, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
    }
}

private enum MetricPalette {
    case fiveHour
    case sevenDay

    var gradient: LinearGradient {
        switch self {
        case .fiveHour:
            return LinearGradient(
                colors: [Color(red: 0.14, green: 0.29, blue: 0.55), Color(red: 0.25, green: 0.43, blue: 0.70)],
                startPoint: .topLeading,
                endPoint: .bottomTrailing
            )
        case .sevenDay:
            return LinearGradient(
                colors: [Color(red: 0.12, green: 0.67, blue: 0.53), Color(red: 0.18, green: 0.80, blue: 0.62)],
                startPoint: .topLeading,
                endPoint: .bottomTrailing
            )
        }
    }

}
