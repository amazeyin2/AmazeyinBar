import AppKit
import Combine
import Foundation
import Network
import SwiftUI
@preconcurrency import UserNotifications

@MainActor
final class WebhookStore: NSObject, ObservableObject {
    private static let lockPath = "/lock"
    private static let unlockPath = "/unlock"
    @Published private(set) var clipboardSession: ClipboardSession?

    func setClipboardReceiving(_ enabled: Bool) {
        clipboardSession = enabled && currentConfig?.enabled == true ? ClipboardSession() : nil
    }
    @Published private(set) var endpointSummary = "未启用"
    @Published private(set) var lastNotificationSummary: String?
    @Published private(set) var authorizationSummary = "未检查"

    private let configStore: ConfigStore
    private let notificationCenter = UNUserNotificationCenter.current()
    private var listener: NWListener?
    private var authorizationCancellable: AnyCancellable?
    private var configCancellable: AnyCancellable?
    private var currentConfig: WebhookConfig?
    private let logFileURL: URL

    init(configStore: ConfigStore) {
        self.configStore = configStore
        self.logFileURL = configStore.appSupportDirectory.appendingPathComponent("webhook.log")
        super.init()
        notificationCenter.delegate = self
        log("WebhookStore init")
        configCancellable = configStore.$config
            .map(\.webhook)
            .removeDuplicates()
            .sink { [weak self] webhook in
                self?.apply(config: webhook)
            }
        authorizationCancellable = configStore.$config
            .map(\.notificationsAllowed)
            .removeDuplicates()
            .sink { [weak self] allowed in
                if allowed { self?.requestNotificationAuthorization() }
            }
    }

    private func requestNotificationAuthorization() {
        notificationCenter.requestAuthorization(options: [.alert, .badge, .sound]) { [weak self] granted, error in
            Task { @MainActor in
                if let error {
                    self?.authorizationSummary = "授权失败：\(error.localizedDescription)"
                    self?.log("Notification authorization error: \(error.localizedDescription)")
                } else {
                    self?.authorizationSummary = granted ? "已授权" : "未授权"
                    self?.log("Notification authorization granted: \(granted)")
                }
                await self?.refreshAuthorizationStatus()
            }
        }
    }

    var statusColor: Color {
        guard let config = currentConfig, config.enabled else { return .secondary }
        return listener == nil ? .orange : .green
    }

    var authorizationColor: Color {
        if authorizationSummary.contains("已授权") {
            return .green
        }
        if authorizationSummary.contains("未决定") || authorizationSummary.contains("临时") {
            return .orange
        }
        return .red
    }

    func copySampleCurl() {
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        pasteboard.setString(sampleCurlCommand(), forType: .string)
    }

    func sendTestNotification() async {
        guard configStore.config.notificationsAllowed else { return }
        let settings = await notificationCenter.notificationSettings()
        guard settings.authorizationStatus == .authorized || settings.authorizationStatus == .provisional else {
            log("Test notification blocked by authorization status: \(settings.authorizationStatus.rawValue)")
            await presentAuthorizationGuidance()
            return
        }

        let payload = WebhookNotificationPayload(
            title: "AmazeyinBar",
            subtitle: "Webhook 测试",
            message: "桌面通知链路可用",
            sound: true,
            url: nil
        )
        await presentNotification(payload)
    }

    private func apply(config: WebhookConfig?) {
        currentConfig = config
        listener?.cancel()
        listener = nil
        if config?.enabled != true { clipboardSession = nil }
        log("Apply webhook configuration")

        guard let config, config.enabled else {
            endpointSummary = "未启用"
            log("Webhook disabled")
            return
        }

        guard let port = NWEndpoint.Port(rawValue: UInt16(config.port)) else {
            endpointSummary = "端口无效：\(config.port)"
            log("Invalid port: \(config.port)")
            return
        }

        do {
            let parameters = NWParameters.tcp
            parameters.allowLocalEndpointReuse = true
            let listener = try NWListener(using: parameters, on: port)
            listener.stateUpdateHandler = { [weak self] state in
                Task { @MainActor in
                    self?.handleListenerState(state, config: config)
                }
            }
            listener.newConnectionHandler = { [weak self] connection in
                self?.handle(connection: connection, config: config)
            }
            listener.start(queue: .global(qos: .userInitiated))
            self.listener = listener
            endpointSummary = "启动中：\(config.bindAddress):\(config.port)\(config.normalizedPath)"
            log("Listener starting on \(config.bindAddress):\(config.port)\(config.normalizedPath)")
        } catch {
            endpointSummary = "启动失败：\(error.localizedDescription)"
            log("Listener start failed: \(error.localizedDescription)")
        }
    }

    private func handleListenerState(_ state: NWListener.State, config: WebhookConfig) {
        log("Listener state changed: \(String(describing: state))")
        switch state {
        case .ready:
            endpointSummary = "监听中：\(config.bindAddress):\(config.port)\(config.normalizedPath)"
        case .failed(let error):
            endpointSummary = "监听失败：\(error.localizedDescription)"
            listener?.cancel()
            listener = nil
        case .cancelled:
            if currentConfig?.enabled == true {
                endpointSummary = "已停止"
            }
        default:
            break
        }
    }

    nonisolated private func handle(connection: NWConnection, config: WebhookConfig) {
        connection.start(queue: .global(qos: .userInitiated))
        receive(on: connection, config: config, buffer: RequestBuffer())
    }

    nonisolated private func receive(on connection: NWConnection, config: WebhookConfig, buffer: RequestBuffer) {
        connection.receive(minimumIncompleteLength: 1, maximumLength: 64 * 1024) { [weak self] data, _, isComplete, error in
            guard let self else { return }

            if let error {
                self.respond(on: connection, status: 500, body: ["ok": false, "error": error.localizedDescription])
                return
            }

            if let data {
                buffer.data.append(data)
            }

            guard buffer.data.count <= ClipboardSession.maxPacketBytes + 16384 else {
                self.respond(on: connection, status: 413, body: ["ok": false, "error": "Request too large"])
                return
            }
            do {
                if let request = try HTTPRequestParser.parse(buffer.data) {
                    Task { @MainActor in
                        await self.process(request: request, on: connection, config: config)
                    }
                    return
                }
            } catch {
                self.respond(on: connection, status: 400, body: ["ok": false, "error": "Invalid HTTP headers"])
                return
            }

            if isComplete {
                self.respond(on: connection, status: 400, body: ["ok": false, "error": "Malformed HTTP request"])
                return
            }

            self.receive(on: connection, config: config, buffer: buffer)
        }
    }

    private func process(request: HTTPRequest, on connection: NWConnection, config: WebhookConfig) async {
        if request.path == "/clipboard" {
            guard request.method == "POST" else {
                respond(on: connection, status: 405, body: ["ok": false])
                return
            }
            guard clipboardSession != nil,
                  let session = CGSessionCopyCurrentDictionary() as? [String: Any],
                  session["CGSSessionScreenIsLocked"] as? Bool != true else {
                respond(on: connection, status: 403, body: ["ok": false])
                return
            }
            guard let content = clipboardSession?.accept(request.body) else {
                respond(on: connection, status: 401, body: ["ok": false])
                return
            }
            let ok = (try? content.write(to: .general, downloads: .downloadsDirectory)) == true
            respond(on: connection, status: ok ? 200 : 500, body: ["ok": ok])
            return
        }
        let isNotificationRequest = request.path == config.normalizedPath
        let isLockRequest = request.path == Self.lockPath
        let isUnlockRequest = request.path == Self.unlockPath
        guard isNotificationRequest || isLockRequest || isUnlockRequest else {
            respond(on: connection, status: 404, body: ["ok": false, "error": "Not found"])
            return
        }

        guard request.method == "POST" || (request.method == "GET" && isNotificationRequest) else {
            respond(on: connection, status: 405, body: ["ok": false, "error": "Method not allowed"])
            return
        }

        if let token = config.trimmedToken, !request.isAuthorized(expectedToken: token) {
            log("Unauthorized request for \(request.path)")
            respond(on: connection, status: 401, body: ["ok": false, "error": "Unauthorized"])
            return
        }

        if request.method == "GET" {
            respond(on: connection, status: 200, body: ["ok": true, "message": "Webhook receiver is running"])
            return
        }

        if isLockRequest {
            guard config.allowsLockRequests else {
                log("Rejected lock request because allowLockRequests is disabled")
                respond(on: connection, status: 403, body: ["ok": false, "error": "Lock requests are disabled"])
                return
            }
            await lockScreen()
            respond(on: connection, status: 200, body: ["ok": true, "action": "lock", "message": "Display sleep requested"])
            return
        }

        if isUnlockRequest {
            await wakeDisplay()
            respond(
                on: connection,
                status: 200,
                body: [
                    "ok": true,
                    "action": "unlock",
                    "message": "Display wake requested; macOS authentication is still required for a locked session"
                ]
            )
            return
        }

        do {
            let payload = try request.notificationPayload()
            log("Accepted webhook: \(payload.title) / \(payload.message)")
            await presentNotification(payload)
            respond(
                on: connection,
                status: 200,
                body: [
                    "ok": true,
                    "title": payload.title,
                    "message": payload.message
                ]
            )
        } catch {
            log("Invalid payload: \(error.localizedDescription)")
            respond(on: connection, status: 400, body: ["ok": false, "error": error.localizedDescription])
        }
    }

    private func presentNotification(_ payload: WebhookNotificationPayload) async {
        let summary = [payload.title, payload.message]
            .filter { !$0.isEmpty }
            .joined(separator: " - ")
        lastNotificationSummary = summary.isEmpty ? "收到一条通知" : summary

        guard configStore.config.notificationsAllowed else { return }
        let settings = await notificationCenter.notificationSettings()
        guard configStore.config.notificationsAllowed else { return }
        guard settings.authorizationStatus == .authorized || settings.authorizationStatus == .provisional else {
            log("Native notification unavailable, authorization status: \(settings.authorizationStatus.rawValue)")
            return
        }

        let content = UNMutableNotificationContent()
        content.title = payload.title
        content.subtitle = payload.subtitle ?? ""
        content.body = payload.message
        if payload.sound ?? true {
            content.sound = .default
        }

        let identifier = UUID().uuidString
        let request = UNNotificationRequest(identifier: identifier, content: content, trigger: nil)
        do {
            try await notificationCenter.add(request)
            log("Notification queued: \(payload.title)")
        } catch {
            log("Notification queue failed: \(error.localizedDescription)")
        }
    }

    private func lockScreen() async {
        // macOS decides whether waking from display sleep requires authentication.
        launchSystemCommand("/usr/bin/pmset", arguments: ["displaysleepnow"])
        log("Lock endpoint requested display sleep")
    }

    private func wakeDisplay() async {
        // This wakes a sleeping display but deliberately cannot bypass the lock screen.
        launchSystemCommand("/usr/bin/caffeinate", arguments: ["-u", "-t", "1"])
        log("Unlock endpoint requested display wake")
    }

    private func launchSystemCommand(_ executablePath: String, arguments: [String]) {
        let process = Process()
        process.executableURL = URL(fileURLWithPath: executablePath)
        process.arguments = arguments
        do {
            try process.run()
        } catch {
            log("System command failed: \(executablePath) \(error.localizedDescription)")
        }
    }

    private func presentAuthorizationGuidance() async {
        await MainActor.run {
            let alert = NSAlert()
            alert.messageText = "AmazeyinBar 还没有通知权限"
            alert.informativeText = "当前只走 App 原生通知。请在系统设置里允许 AmazeyinBar 的通知，然后再点一次“发送本机测试通知”。"
            alert.alertStyle = .warning
            alert.addButton(withTitle: "打开通知设置")
            alert.addButton(withTitle: "稍后")
            NSApplication.shared.activate(ignoringOtherApps: true)
            let response = alert.runModal()
            if response == .alertFirstButtonReturn {
                openNotificationSettings()
            }
        }
    }

    private func openNotificationSettings() {
        guard let url = URL(string: "x-apple.systempreferences:com.apple.Notifications-Settings.extension") else {
            return
        }
        NSWorkspace.shared.open(url)
    }

    private func refreshAuthorizationStatus() async {
        let settings = await notificationCenter.notificationSettings()
        switch settings.authorizationStatus {
        case .authorized:
            authorizationSummary = "已授权"
        case .denied:
            authorizationSummary = "已拒绝"
        case .notDetermined:
            authorizationSummary = "未决定"
        case .provisional:
            authorizationSummary = "临时授权"
        case .ephemeral:
            authorizationSummary = "临时会话授权"
        @unknown default:
            authorizationSummary = "未知"
        }
        log("Authorization status: \(authorizationSummary)")
    }

    private func log(_ message: String) {
        let formatter = ISO8601DateFormatter()
        let line = "[\(formatter.string(from: Date()))] \(message)\n"
        if let data = line.data(using: .utf8) {
            if FileManager.default.fileExists(atPath: logFileURL.path) {
                if let handle = try? FileHandle(forWritingTo: logFileURL) {
                    try? handle.seekToEnd()
                    try? handle.write(contentsOf: data)
                    try? handle.close()
                }
            } else {
                try? data.write(to: logFileURL, options: .atomic)
            }
        }
    }

    nonisolated private func respond(on connection: NWConnection, status: Int, body: [String: Any]) {
        let data = (try? JSONSerialization.data(withJSONObject: body, options: [.prettyPrinted])) ?? Data("{}".utf8)
        let statusText = HTTPResponse.statusText(for: status)
        var response = "HTTP/1.1 \(status) \(statusText)\r\n"
        response += "Content-Type: application/json; charset=utf-8\r\n"
        response += "Content-Length: \(data.count)\r\n"
        response += "Connection: close\r\n\r\n"

        var payload = Data(response.utf8)
        payload.append(data)

        connection.send(content: payload, completion: .contentProcessed { _ in
            connection.cancel()
        })
    }

    private func sampleCurlCommand() -> String {
        guard let config = currentConfig, config.enabled else {
            return "Webhook 未启用"
        }

        let tokenQuery = config.trimmedToken.map { "?token=\($0)" } ?? ""
        return """
        curl -X POST "http://你的Mac局域网IP:\(config.port)\(config.normalizedPath)\(tokenQuery)" \
          -H "Content-Type: application/json" \
          -d '{"title":"Jenkins","subtitle":"构建完成","message":"job 执行成功"}'

        # 锁屏 / 唤醒显示器（与通知端点共用 token）
        curl -X POST "http://你的Mac局域网IP:\(config.port)/lock\(tokenQuery)"
        curl -X POST "http://你的Mac局域网IP:\(config.port)/unlock\(tokenQuery)"
        """
    }
}

extension WebhookStore: UNUserNotificationCenterDelegate {
    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        willPresent notification: UNNotification
    ) async -> UNNotificationPresentationOptions {
        await MainActor.run {
            configStore.config.notificationsAllowed ? [.banner, .list, .sound] : []
        }
    }
}

private struct WebhookNotificationPayload: Decodable {
    let title: String
    let subtitle: String?
    let message: String
    let sound: Bool?
    let url: String?
}

private struct HTTPRequest {
    let method: String
    let path: String
    let headers: [String: String]
    let body: Data
    let queryItems: [String: String]

    func isAuthorized(expectedToken: String) -> Bool {
        if queryItems["token"] == expectedToken {
            return true
        }
        if headers["x-webhook-token"] == expectedToken || headers["token"] == expectedToken {
            return true
        }
        if let authorization = headers["authorization"] {
            let bearer = authorization.replacingOccurrences(of: "Bearer ", with: "")
            if bearer == expectedToken {
                return true
            }
        }
        return false
    }

    func notificationPayload() throws -> WebhookNotificationPayload {
        if body.isEmpty {
            return WebhookNotificationPayload(
                title: queryItems["title"] ?? "Webhook 通知",
                subtitle: queryItems["subtitle"],
                message: queryItems["message"] ?? queryItems["body"] ?? "收到一条通知",
                sound: true,
                url: queryItems["url"]
            )
        }

        if let jsonObject = try? JSONSerialization.jsonObject(with: body) as? [String: Any] {
            let title = (jsonObject["title"] as? String)?.nonEmpty ?? "Webhook 通知"
            let subtitle = (jsonObject["subtitle"] as? String)?.nonEmpty
            let message =
                (jsonObject["message"] as? String)?.nonEmpty
                ?? (jsonObject["body"] as? String)?.nonEmpty
                ?? (jsonObject["text"] as? String)?.nonEmpty
                ?? "收到一条通知"
            let sound = jsonObject["sound"] as? Bool
            let url = (jsonObject["url"] as? String)?.nonEmpty
            return WebhookNotificationPayload(title: title, subtitle: subtitle, message: message, sound: sound, url: url)
        }

        if let plainText = String(data: body, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines).nonEmpty {
            return WebhookNotificationPayload(title: "Webhook 通知", subtitle: nil, message: plainText, sound: true, url: nil)
        }

        throw WebhookError.invalidPayload
    }
}

private enum WebhookError: LocalizedError {
    case invalidPayload

    var errorDescription: String? {
        switch self {
        case .invalidPayload:
            return "Request body must be JSON or plain text"
        }
    }
}

// A connection starts its next receive only after the previous callback finishes appending.
private final class RequestBuffer: @unchecked Sendable {
    var data = Data()
}

private enum HTTPRequestParser {
    static func parse(_ data: Data) throws -> HTTPRequest? {
        guard let separatorRange = data.prefix(16384).range(of: Data("\r\n\r\n".utf8)) else {
            if data.count >= 16384 { throw WebhookError.invalidPayload }
            return nil
        }

        let headerData = data.subdata(in: 0..<separatorRange.lowerBound)
        guard let headerString = String(data: headerData, encoding: .utf8) else {
            return nil
        }

        let lines = headerString.components(separatedBy: "\r\n")
        guard let requestLine = lines.first else { return nil }
        let parts = requestLine.components(separatedBy: " ")
        guard parts.count >= 2 else { return nil }

        let method = parts[0]
        let target = parts[1]
        let url = URLComponents(string: target)
        let path = url?.path.nilIfEmpty ?? target

        var headers: [String: String] = [:]
        for line in lines.dropFirst() {
            guard let index = line.firstIndex(of: ":") else { continue }
            let key = line[..<index].trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            let value = line[line.index(after: index)...].trimmingCharacters(in: .whitespacesAndNewlines)
            headers[key] = value
        }

        guard let contentLength = Int(headers["content-length"] ?? "0"),
              contentLength >= 0, contentLength <= ClipboardSession.maxPacketBytes,
              headers["transfer-encoding"] == nil else {
            throw WebhookError.invalidPayload
        }
        let bodyStart = separatorRange.upperBound
        let bodyLength = data.count - bodyStart
        guard bodyLength >= contentLength else { return nil }
        let body = data.subdata(in: bodyStart..<(bodyStart + contentLength))

        let queryItems = Dictionary((url?.queryItems ?? []).map { ($0.name, $0.value ?? "") }, uniquingKeysWith: { first, _ in first })

        return HTTPRequest(
            method: method,
            path: path,
            headers: headers,
            body: body,
            queryItems: queryItems
        )
    }
}

private enum HTTPResponse {
    static func statusText(for status: Int) -> String {
        switch status {
        case 200: "OK"
        case 400: "Bad Request"
        case 401: "Unauthorized"
        case 403: "Forbidden"
        case 404: "Not Found"
        case 405: "Method Not Allowed"
        case 413: "Payload Too Large"
        default: "Internal Server Error"
        }
    }
}

private extension String {
    var nonEmpty: String? {
        trimmingCharacters(in: .whitespacesAndNewlines).nilIfEmpty
    }
}
