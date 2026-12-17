import SwiftUI
import UserNotifications

/// App state: polls your Mac every few seconds while the app is open.
@MainActor
final class Store: ObservableObject {
    @Published var paired = API.shared.base != nil
    @Published var state: StatePayload?
    @Published var tasks: [TaskRow] = []
    @Published var activity: [API.Activity] = []
    @Published var error: String?
    @Published var toast: String?
    @Published var lastSync: Date?

    private var loop: Task<Void, Never>?
    private var seenApprovals = Set<String>()
    private var primed = false

    init() {
        NotificationCenter.default.addObserver(forName: .corralUnpaired, object: nil, queue: .main) { [weak self] _ in
            Task { @MainActor in self?.paired = false; self?.stop() }
        }
    }

    var approvals: [Approval] { state?.approvals ?? [] }
    var chats: [ChatRow] { state?.chats ?? [] }
    var working: [ChatRow] { chats.filter { $0.state == "working" } }
    func approval(for chat: String) -> Approval? { approvals.first { $0.chatId == chat } }

    func start() {
        #if DEBUG
        if ProcessInfo.processInfo.arguments.contains("-demo") { loadDemo(); return }
        #endif
        guard paired, loop == nil else { return }
        loop = Task { [weak self] in
            while !Task.isCancelled {
                await self?.refresh()
                // Every 3 s while an agent works or waits on you, every 10 s when all is quiet,
                // 20 s on Low Power Mode or when your Mac can't be reached.
                let busy = await MainActor.run { (self?.approvals.isEmpty == false) || (self?.working.isEmpty == false) }
                let offline = await MainActor.run { self?.error != nil }
                let low = ProcessInfo.processInfo.isLowPowerModeEnabled
                let wait: Double = offline || low ? 20 : busy ? 3 : 10
                try? await Task.sleep(for: .seconds(wait))
            }
        }
    }
    func stop() { loop?.cancel(); loop = nil }

    func refresh() async {
        do {
            async let s = API.shared.state()
            async let t = API.shared.tasks()
            let (st, ts) = try await (s, t)
            withAnimation(.snappy) { state = st; tasks = ts }
            error = nil
            lastSync = .now
            notifyNew(st.approvals)
            if let a = try? await API.shared.activity() { withAnimation(.snappy) { activity = a } }
        } catch {
            if paired { self.error = error.localizedDescription }
        }
    }

    /// A gentle buzz (and a notification if the app is in the background) for each new request.
    private func notifyNew(_ list: [Approval]) {
        // The first load is what's already waiting: no buzz for that.
        if primed {
            for a in list where !seenApprovals.contains(a.id) {
                UINotificationFeedbackGenerator().notificationOccurred(.warning)
                let c = UNMutableNotificationContent()
                c.title = "\(a.title) needs you"
                c.body = a.tool.isEmpty ? a.message : "\(a.tool): \(a.detail)"
                c.sound = .default
                c.categoryIdentifier = NotificationActions.category
                c.userInfo = ["chat": a.chatId, "since": NSNumber(value: a.since)]
                UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: a.id, content: c, trigger: nil))
            }
        }
        primed = true
        seenApprovals = Set(list.map(\.id))
    }

    func pair(_ link: String) async {
        do {
            try await API.shared.pair(link: link)
            paired = true
            error = nil
            _ = try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound, .badge])
            start()
        } catch { self.error = error.localizedDescription }
    }

    func unpair() async {
        stop()
        await API.shared.logout()
        paired = false
        state = nil
        tasks = []
        activity = []
        primed = false
        seenApprovals = []
    }

    /// Runs an action, shows a short confirmation, refreshes.
    @discardableResult
    func act(_ done: String, _ work: @escaping () async throws -> Void) async -> Bool {
        var ok = true
        do {
            try await work()
            UIImpactFeedbackGenerator(style: .medium).impactOccurred()
            show(done)
        } catch {
            ok = false
            UINotificationFeedbackGenerator().notificationOccurred(.error)
            show(error.localizedDescription)
        }
        await refresh()
        return ok
    }

    func show(_ text: String) {
        withAnimation(.snappy) { toast = text }
        Task { try? await Task.sleep(for: .seconds(2.4)); if toast == text { withAnimation(.snappy) { toast = nil } } }
    }
}

extension Color {
    init(hex: String) {
        var s = hex.trimmingCharacters(in: CharacterSet(charactersIn: "#"))
        if s.count == 3 { s = s.map { "\($0)\($0)" }.joined() }
        let v = UInt64(s, radix: 16) ?? 0x7c9cff
        self.init(red: Double((v >> 16) & 0xff) / 255, green: Double((v >> 8) & 0xff) / 255, blue: Double(v & 0xff) / 255)
    }
    static let accentC = Color(hex: "#7c9cff")
    static let bg = Color(hex: "#0b0b0c")
    static let card = Color(hex: "#151518")
    static let line = Color.white.opacity(0.08)
    static let working = Color(hex: "#5ee08f")
    static let waiting = Color(hex: "#ffb340")
}

func relative(_ unixMsOrS: Double?) -> String {
    guard var t = unixMsOrS, t > 0 else { return "" }
    if t > 10_000_000_000 { t /= 1000 }
    return RelativeDateTimeFormatter().localizedString(for: Date(timeIntervalSince1970: t), relativeTo: .now)
}

#if DEBUG
extension Store {
    /// Sample data for checking layouts in the simulator (launch with -demo). Not in release builds.
    func loadDemo() {
        let now = Date().timeIntervalSince1970 * 1000
        func c(_ id: String, _ t: String, _ acc: String, _ col: String, _ ag: String, _ f: String, _ st: String, _ ago: Double, prov: String? = nil) -> ChatRow {
            ChatRow(id: id, title: t, account: acc, color: col, agent: ag, provider: prov, folder: f, state: st, running: st != "idle", queue: nil, pausedUntil: nil, lastActive: now - ago * 60000)
        }
        let chats = [
            c("1", "Fix checkout bug", "Kvanta", "#7c9cff", "claude", "kvanta", "working", 1),
            c("2", "Menu sync", "Tapli", "#e5d36b", "claude", "tapli-menu-magic", "waiting", 2),
            c("3", "Refactor auth", "Northwind", "#f2a65a", "codex", "Northwind", "working", 3),
            c("4", "Landing page", "Lumen", "#e07a9a", "claude", "lumen", "idle", 90),
            c("5", "Brain polish", "This Mac", "#7c9cff", "claude", "corral", "idle", 400),
            c("6", "Write tests", "Kvanta", "#7c9cff", "codex", "kvanta", "idle", 1500),
        ]
        state = StatePayload(chats: chats,
            approvals: [Approval(chatId: "2", title: "Menu sync", account: "Tapli", color: "#e5d36b", folder: "tapli-menu-magic", tool: "Bash", detail: "npm run migrate -- --env staging", message: "", since: UInt64(now - 60000))],
            usage: [Usage(account: "Kvanta", color: "#7c9cff", session: Win(used: 42, resetsAt: nil), weekly: Win(used: 18, resetsAt: nil)),
                    Usage(account: "Tapli", color: "#e5d36b", session: Win(used: 71, resetsAt: nil), weekly: Win(used: 55, resetsAt: nil)),
                    Usage(account: "Northwind", color: "#f2a65a", session: Win(used: 12, resetsAt: nil), weekly: Win(used: 30, resetsAt: nil))],
            now: now)
        tasks = [TaskRow(id: "t1", title: "Add dark mode to settings", status: "running", agent: "claude", note: "kvanta", chatId: "1"),
                 TaskRow(id: "t2", title: "Bump dependencies", status: "todo", agent: "codex", note: "corral", chatId: nil)]
        let json = #"{"activity":[{"chatId":"1","title":"Fix checkout bug","project":"/u/kvanta","cwd":"/u/kvanta","state":"working","tool":"Edit","action":"editing","file":"src/checkout.ts","changed":[{"path":"src/checkout.ts","status":"M","added":24,"deleted":6},{"path":"src/cart.test.ts","status":"??","added":40,"deleted":0}]},{"chatId":"3","title":"Refactor auth","project":"/u/Northwind","cwd":"/u/Northwind","state":"working","tool":"Read","action":"reading","file":"auth/session.rs","changed":[]}]}"#
        activity = (try? JSONDecoder().decode([String: [API.Activity]].self, from: Data(json.utf8)))?["activity"] ?? []
        error = nil; lastSync = .now; paired = true
    }
}
#endif

/// Allow and Deny right on the notification, so a request can be answered from the lock screen.
/// Allow needs the phone unlocked (Face ID); Deny doesn't.
final class NotificationActions: NSObject, UNUserNotificationCenterDelegate {
    static let shared = NotificationActions()
    static let category = "corral.approval"

    func register() {
        let allow = UNNotificationAction(identifier: "allow", title: "Allow", options: [.authenticationRequired], icon: UNNotificationActionIcon(systemImageName: "checkmark"))
        let deny = UNNotificationAction(identifier: "deny", title: "Deny", options: [.destructive], icon: UNNotificationActionIcon(systemImageName: "xmark"))
        let cat = UNNotificationCategory(identifier: Self.category, actions: [allow, deny], intentIdentifiers: [], options: [])
        let c = UNUserNotificationCenter.current()
        c.setNotificationCategories([cat])
        c.delegate = self
    }

    // Show requests as banners even while the app is open.
    func userNotificationCenter(_ center: UNUserNotificationCenter, willPresent n: UNNotification) async -> UNNotificationPresentationOptions {
        [.banner, .sound, .list]
    }

    func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive r: UNNotificationResponse) async {
        let info = r.notification.request.content.userInfo
        guard r.actionIdentifier == "allow" || r.actionIdentifier == "deny",
              let chat = info["chat"] as? String, let since = (info["since"] as? NSNumber)?.uint64Value else { return }
        let allow = r.actionIdentifier == "allow"
        do {
            try await API.shared.approveRaw(chat: chat, since: since, allow: allow)
        } catch {
            let c = UNMutableNotificationContent()
            c.title = "Couldn't \(allow ? "allow" : "deny") that request"
            c.body = error.localizedDescription
            try? await UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: UUID().uuidString, content: c, trigger: nil))
        }
    }
}
