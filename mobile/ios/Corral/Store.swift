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
    /// The message is an error: it stays until you dismiss it.
    @Published var toastStays = false
    @Published var lastSync: Date?

    /// What you were writing in each chat, kept while the app is open.
    var drafts: [String: String] = [:]
    private var loop: Task<Void, Never>?
    private var seenApprovals = Set<String>()
    private var primed = false
    /// Looks started, and the newest one shown: a slow answer never replaces a newer one.
    private var asked = 0
    private var shown = 0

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
        asked += 1
        let mine = asked
        do {
            async let s = API.shared.state()
            async let t = API.shared.tasks()
            let (st, ts) = try await (s, t)
            guard paired, mine > shown else { return }
            shown = mine
            withAnimation(.snappy) { state = st; tasks = ts }
            error = nil
            lastSync = .now
            notifyNew(st.approvals)
            if let a = try? await API.shared.activity(), mine == shown { withAnimation(.snappy) { activity = a } }
        } catch {
            // Cut off because the app went to the background: that says nothing about your Mac.
            if paired, !Task.isCancelled, mine > shown { self.error = error.localizedDescription }
        }
    }

    /// A gentle buzz and a banner for each new request. Only while the app is open: iOS pauses it in
    /// the background, and Corral has no server that could send a push.
    private func notifyNew(_ list: [Approval]) {
        // The first load is what's already waiting: no buzz for that.
        if primed {
            for a in list where !seenApprovals.contains(a.id) {
                UINotificationFeedbackGenerator().notificationOccurred(.warning)
                let c = UNMutableNotificationContent()
                c.title = "\(a.title) needs you"
                c.body = !a.hasDetail ? "\(a.message) Open it on your Mac to see what it wants." : a.tool.isEmpty ? a.detail : "\(a.tool): \(a.detail)"
                c.sound = .default
                c.categoryIdentifier = a.hasDetail ? NotificationActions.category : NotificationActions.blind
                c.userInfo = ["chat": a.chatId, "since": NSNumber(value: a.since)]
                UNUserNotificationCenter.current().add(UNNotificationRequest(identifier: a.id, content: c, trigger: nil))
            }
        }
        primed = true
        let now = Set(list.map(\.id))
        // Answered somewhere else: its Allow and Deny are of no use any more.
        let gone = seenApprovals.subtracting(now)
        if !gone.isEmpty { UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: Array(gone)) }
        seenApprovals = now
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
        let told = await API.shared.logout()
        paired = false
        error = told ? nil : "This phone is unpaired, but your Mac couldn't be told. Remove it there too: Corral › Settings › Phone."
        state = nil
        tasks = []
        activity = []
        primed = false
        UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: Array(seenApprovals))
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
            show(error.localizedDescription, stays: true)
        }
        await refresh()
        return ok
    }

    func show(_ text: String, stays: Bool = false) {
        withAnimation(.snappy) { toast = text; toastStays = stays }
        AccessibilityNotification.Announcement(text).post()
        if stays { return }
        let seconds = max(2.4, Double(text.count) / 18)
        Task { try? await Task.sleep(for: .seconds(seconds)); if toast == text { withAnimation(.snappy) { toast = nil } } }
    }
}

extension Color {
    init(hex: String) {
        var s = hex.trimmingCharacters(in: CharacterSet(charactersIn: "#"))
        if s.count == 3 { s = s.map { "\($0)\($0)" }.joined() }
        let v = UInt64(s, radix: 16) ?? 0x7c9cff
        self.init(red: Double((v >> 16) & 0xff) / 255, green: Double((v >> 8) & 0xff) / 255, blue: Double(v & 0xff) / 255)
    }
    /// Second and third level text of this look.
    static var ink2: Color { Look.current.ink.1 }
    static var ink3: Color { Look.current.ink.2 }
    /// An account's or a model's own colour, darkened on the light looks when it's too pale to see there.
    static func tint(_ hex: String) -> Color {
        guard Look.current.light else { return Color(hex: hex) }
        let light = Look.luminance(hex)
        return light > 0.22 ? Color(hex: hex).mix(with: .black, by: min(0.55, 0.2 + light * 0.5)) : Color(hex: hex)
    }
    static var accentC: Color { Color(hex: Look.current.accent) }
    static var bg: Color { Color(hex: Look.current.bg) }
    static var card: Color { Color(hex: Look.current.card) }
    /// Text and icons on the accent colour: black or white, whichever reads better.
    static var onAccent: Color { Look.current.accentIsLight ? .black : .white }
    static var warn: Color { Color(hex: Look.current.light ? "#7a3f00" : "#ffb340") }
    static var bad: Color { Color(hex: Look.current.light ? "#a3150f" : "#ff6b63") }
    static var line: Color { Look.current.light ? Color.black.opacity(0.12) : Color.white.opacity(0.08) }
    /// Recessed boxes (commands, code): dark on dark looks, a soft tint on light ones.
    static var inset: Color { Look.current.light ? Color.black.opacity(0.06) : Color.black.opacity(0.35) }
    static var working: Color { Color(hex: Look.current.working) }
    static var waiting: Color { Color(hex: Look.current.waiting) }
}

/// The same styles as Customize on the Mac.
enum Look: String, CaseIterable, Identifiable {
    case corral, glass, glassLight, vintage, windows, win95, nokia
    var id: String { rawValue }
    static var current: Look { Look(rawValue: UserDefaults.standard.string(forKey: "look") ?? "") ?? .corral }

    var name: String {
        switch self {
        case .corral: "Corral"; case .glass: "Liquid Glass"; case .glassLight: "Glass White"
        case .vintage: "Vintage"; case .windows: "Windows 11"; case .win95: "Windows 95"; case .nokia: "Nokia"
        }
    }
    var light: Bool { [.glassLight, .vintage, .win95, .nokia].contains(self) }
    var scheme: ColorScheme { light ? .light : .dark }
    var bg: String {
        switch self {
        case .corral: "#0d0e11"; case .glass: "#0d0f16"; case .glassLight: "#f2f3f8"; case .vintage: "#f1e8d4"
        case .windows: "#202020"; case .win95: "#c0c0c0"; case .nokia: "#c3d4a0"
        }
    }
    var card: String {
        switch self {
        case .corral: "#17181d"; case .glass: "#171a24"; case .glassLight: "#ffffff"; case .vintage: "#e8dcc2"
        case .windows: "#2b2b2b"; case .win95: "#dcdcdc"; case .nokia: "#b7c995"
        }
    }
    var accent: String {
        switch self {
        case .corral: "#7c9cff"; case .glass, .glassLight: "#0a84ff"; case .vintage: "#a0522d"
        case .windows: "#4cc2ff"; case .win95: "#000080"; case .nokia: "#1b2410"
        }
    }
    static func luminance(_ hex: String) -> Double {
        let v = UInt64(hex.drop { $0 == "#" }, radix: 16) ?? 0
        let part = { (shift: UInt64) -> Double in
            let c = Double((v >> shift) & 0xff) / 255
            return c <= 0.04 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4)
        }
        return 0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0)
    }
    var accentIsLight: Bool { Look.luminance(accent) > 0.18 }
    /// Status colours that read on this look's background.
    var working: String {
        switch self {
        case .win95, .nokia: "#0b4a1e"; case .glassLight, .vintage: "#1a6a3b"; default: "#5ee08f"
        }
    }
    var waiting: String {
        switch self {
        case .win95, .nokia: "#5c3600"; case .glassLight, .vintage: "#7d4e00"; default: "#ffb340"
        }
    }
    /// Text: main, second and third level. The system's greys are too faint on the coloured looks.
    var ink: (Color, Color, Color) {
        switch self {
        case .corral, .glass, .windows: (.white, .white.opacity(0.68), .white.opacity(0.52))
        case .glassLight: (Color(hex: "#111114"), Color(hex: "#111114").opacity(0.68), Color(hex: "#111114").opacity(0.6))
        case .vintage: (Color(hex: "#2b2118"), Color(hex: "#2b2118").opacity(0.76), Color(hex: "#2b2118").opacity(0.68))
        case .win95: (.black, .black.opacity(0.78), .black.opacity(0.7))
        case .nokia: (Color(hex: "#1b2410"), Color(hex: "#1b2410").opacity(0.86), Color(hex: "#1b2410").opacity(0.78))
        }
    }
    var design: Font.Design {
        switch self {
        case .corral, .glass, .glassLight, .windows: .default
        case .vintage: .serif
        case .win95, .nokia: .monospaced
        }
    }
    /// Sharp-cornered looks drop the soft radius.
    var radius: CGFloat { [.win95, .nokia].contains(self) ? 2 : (self == .vintage ? 8 : 22) }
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
            c("1", "Fix checkout bug", "Harbor", "#7c9cff", "claude", "harbor", "working", 1),
            c("2", "Menu sync", "Juniper", "#e5d36b", "claude", "juniper-menu", "waiting", 2),
            c("3", "Refactor auth", "Northwind", "#f2a65a", "codex", "Northwind", "working", 3),
            c("4", "Landing page", "Lumen", "#e07a9a", "claude", "lumen", "idle", 90),
            c("5", "Brain polish", "This Mac", "#7c9cff", "claude", "corral", "idle", 400),
            c("6", "Write tests", "Harbor", "#7c9cff", "codex", "harbor", "idle", 1500),
            c("7", "Terminal", "Terminal", "#a1a1aa", "shell", "harbor", "idle", 5),
        ]
        state = StatePayload(chats: chats,
            approvals: [Approval(chatId: "2", title: "Menu sync", account: "Juniper", color: "#e5d36b", folder: "juniper-menu", tool: "Bash", detail: "npm run migrate -- --env staging", message: "", since: UInt64(now - 60000))],
            usage: [Usage(account: "Harbor", color: "#7c9cff", session: Win(used: 42, resetsAt: nil), weekly: Win(used: 18, resetsAt: nil)),
                    Usage(account: "Juniper", color: "#e5d36b", session: Win(used: 71, resetsAt: nil), weekly: Win(used: 55, resetsAt: nil)),
                    Usage(account: "Northwind", color: "#f2a65a", session: Win(used: 12, resetsAt: nil), weekly: Win(used: 30, resetsAt: nil))],
            now: now)
        tasks = [TaskRow(id: "t1", title: "Add dark mode to settings", status: "running", agent: "claude", note: "harbor", chatId: "1", from: nil, fromTitle: nil, yours: nil),
                 TaskRow(id: "t2", title: "Bump dependencies", status: "todo", agent: "codex", note: "corral", chatId: nil, from: nil, fromTitle: nil, yours: nil),
                 TaskRow(id: "t3", title: "Test the login page on a phone", status: "todo", agent: "claude", note: nil, chatId: nil, from: "4", fromTitle: "Landing page", yours: false),
                 TaskRow(id: "t4", title: "Write the release notes", status: "todo", agent: "claude", note: nil, chatId: nil, from: "4", fromTitle: "Landing page", yours: false),
                 TaskRow(id: "t5", title: "Sign in to the app store", status: "todo", agent: "claude", note: nil, chatId: nil, from: "4", fromTitle: "Landing page", yours: true)]
        let json = #"{"activity":[{"chatId":"1","title":"Fix checkout bug","project":"/u/harbor","cwd":"/u/harbor","state":"working","tool":"Edit","action":"editing","file":"src/checkout.ts","changed":[{"path":"src/checkout.ts","status":"M","added":24,"deleted":6},{"path":"src/cart.test.ts","status":"??","added":40,"deleted":0}]},{"chatId":"3","title":"Refactor auth","project":"/u/Northwind","cwd":"/u/Northwind","state":"working","tool":"Read","action":"reading","file":"auth/session.rs","changed":[]}]}"#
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
    /// For a request whose details didn't come through: Deny only.
    static let blind = "corral.approval.blind"

    func register() {
        let allow = UNNotificationAction(identifier: "allow", title: "Allow", options: [.authenticationRequired], icon: UNNotificationActionIcon(systemImageName: "checkmark"))
        let deny = UNNotificationAction(identifier: "deny", title: "Deny", options: [.destructive], icon: UNNotificationActionIcon(systemImageName: "xmark"))
        let cat = UNNotificationCategory(identifier: Self.category, actions: [allow, deny], intentIdentifiers: [], options: [])
        let blind = UNNotificationCategory(identifier: Self.blind, actions: [deny], intentIdentifiers: [], options: [])
        let c = UNUserNotificationCenter.current()
        c.setNotificationCategories([cat, blind])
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
