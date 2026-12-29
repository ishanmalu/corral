import Foundation

// MARK: - Models (match crates/corral-core/src/remote.rs and remote_extra.rs)

struct Win: Codable, Hashable { let used: Double; let resetsAt: Double? }

struct ChatRow: Codable, Identifiable, Hashable {
    let id: String
    let title: String
    let account: String
    let color: String
    let agent: String
    var provider: String? = nil
    let folder: String
    let state: String       // working | waiting | idle
    let running: Bool
    let queue: [String]?
    let pausedUntil: Double?
    let lastActive: Double?
}

struct Approval: Codable, Identifiable, Hashable {
    var id: String { chatId + String(since) }
    let chatId: String
    let title: String
    let account: String
    let color: String
    let folder: String
    let tool: String
    let detail: String
    let message: String
    let since: UInt64
    /// Blank when your Mac couldn't read what the tool wants to do ("null" is a call with no input saved).
    var hasDetail: Bool { let d = detail.trimmingCharacters(in: .whitespacesAndNewlines); return !d.isEmpty && d != "null" }
}

struct Usage: Codable, Identifiable, Hashable {
    var id: String { account }
    let account: String
    let color: String
    let session: Win?
    let weekly: Win?
}

struct StatePayload: Codable {
    let chats: [ChatRow]
    let approvals: [Approval]
    let usage: [Usage]
    let now: Double
}

struct TaskRow: Codable, Identifiable, Hashable {
    let id: String
    let title: String
    let status: String
    let agent: String
    let note: String?
    let chatId: String?
    /// The chat that left this undone, and its name.
    let from: String?
    let fromTitle: String?
    /// Only you can do it.
    let yours: Bool?
}

struct APIError: LocalizedError { let message: String; var errorDescription: String? { message } }

/// `started` is true or false when adding a task, and a count when starting several.
private struct Reply: Decodable {
    var message: String? = nil, started: Bool? = nil, errors: [String] = []
    init() {}
    enum Key: CodingKey { case message, started, errors }
    init(from d: Decoder) throws {
        let c = try d.container(keyedBy: Key.self)
        message = try? c.decode(String.self, forKey: .message)
        started = try? c.decode(Bool.self, forKey: .started)
        errors = (try? c.decode([String].self, forKey: .errors)) ?? []
    }
}

// MARK: - Client

/// Talks to Corral's phone server on your Mac. The session is an HttpOnly cookie
/// kept by the system cookie store, so the app never handles the secret itself.
final class API {
    static let shared = API()
    private let session: URLSession

    private init() {
        let c = URLSessionConfiguration.default
        c.httpCookieStorage = .shared
        c.httpCookieAcceptPolicy = .always
        c.timeoutIntervalForRequest = 10
        session = URLSession(configuration: c)
    }

    var base: URL? {
        get { UserDefaults.standard.string(forKey: "base").flatMap(URL.init(string:)) }
        set { UserDefaults.standard.set(newValue?.absoluteString, forKey: "base") }
    }

    /// Accepts the pairing link Corral shows (http://host:7428/#pair=CODE).
    static func parsePairing(_ text: String) -> (URL, String)? {
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let u = URLComponents(string: t), let scheme = u.scheme, scheme.hasPrefix("http"),
              let host = u.host, let frag = u.fragment, frag.hasPrefix("pair=") else { return nil }
        var b = URLComponents()
        b.scheme = scheme; b.host = host; b.port = u.port; b.path = "/"
        guard let url = b.url else { return nil }
        return (url, String(frag.dropFirst(5)))
    }

    func pair(link: String) async throws {
        guard let (url, code) = Self.parsePairing(link) else {
            throw APIError(message: "That isn't a Corral pairing link. On your Mac, open Corral › Settings › Phone and copy the link or scan its QR code.")
        }
        base = url
        do { try await post("/api/pair", ["code": code]) } catch { base = nil; throw error }
    }

    /// Forgets the Mac either way. False when the Mac couldn't be told, so it still trusts this phone.
    func logout() async -> Bool {
        var told = true
        do { try await post("/api/logout", [String: String]()) } catch { told = false }
        if let base { HTTPCookieStorage.shared.cookies(for: base)?.forEach(HTTPCookieStorage.shared.deleteCookie) }
        self.base = nil
        return told
    }

    func state() async throws -> StatePayload { try await get("/api/state") }
    func tasks() async throws -> [TaskRow] { (try await get("/api/tasks") as [String: [TaskRow]])["tasks"] ?? [] }
    struct Changed: Decodable, Hashable { let path: String; let status: String; let added: Int; let deleted: Int }
    struct Activity: Decodable, Identifiable, Hashable {
        let chatId: String; let title: String; let project: String; let cwd: String; let state: String
        let tool: String; let action: String; let file: String?; let changed: [Changed]
        var id: String { chatId }
    }
    func activity() async throws -> [Activity] { (try await get("/api/activity") as [String: [Activity]])["activity"] ?? [] }
    struct SavedAgent: Decodable, Identifiable, Hashable { let id: String; let name: String; let agent: String; let folder: String?; let schedule: String?; let model: String? }
    struct AgentRun: Decodable, Identifiable, Hashable { let id: String; let name: String; let running: Bool; let changes: String?; let outcome: String?; let startedAt: UInt64; let scheduled: Bool }
    struct AgentsPayload: Decodable { let agents: [SavedAgent]; let runs: [AgentRun] }
    func agents() async throws -> AgentsPayload { try await get("/api/agents") }
    func runAgent(_ id: String) async throws { try await post("/api/agents/run", ["id": id], timeout: 30) }
    func folders() async throws -> [String] { (try await get("/api/folders") as [String: [String]])["folders"] ?? [] }

    struct Live: Decodable { let changed: Bool; let rev: String; let text: String? }
    func live(_ chat: String, rev: String?) async throws -> Live {
        #if DEBUG
        if ProcessInfo.processInfo.arguments.contains("-demo") { return Live(changed: rev == nil, rev: "demo", text: chat == "3" ? ChatDemo.codex : chat == "7" ? ChatDemo.shell : ChatDemo.text) }
        #endif
        let ok = CharacterSet.alphanumerics.union(.init(charactersIn: "-_."))
        var path = "api/live/\(chat.addingPercentEncoding(withAllowedCharacters: ok) ?? chat)?lines=600"
        if let rev, let r = rev.addingPercentEncoding(withAllowedCharacters: ok) { path += "&rev=\(r)" }
        return try await get(path)
    }

    func approve(_ a: Approval, allow: Bool) async throws {
        try await approveRaw(chat: a.chatId, since: a.since, allow: allow)
    }
    func approveRaw(chat: String, since: UInt64, allow: Bool) async throws {
        try await post("/api/approve", ["chat": chat, "allow": allow, "since": since] as [String: Any])
    }
    func prompt(_ chat: String, _ text: String, queue: Bool) async throws {
        try await post("/api/prompt", ["chat": chat, "text": text, "queue": queue] as [String: Any], timeout: 30)
    }
    struct Summary: Decodable {
        struct Todo: Decodable, Hashable { let content: String; let status: String }
        struct File: Decodable, Hashable { let path: String; let status: String; let added: Int; let deleted: Int }
        struct Option: Decodable, Hashable { let label: String; let description: String? }
        struct Question: Decodable { let question: String; let header: String?; let multiSelect: Bool?; let options: [Option]; let since: UInt64? }
        let doing: String?; let state: String; let todos: [Todo]; let files: [File]; let diff: String; let reply: String?; let question: Question?
    }
    func summary(_ chat: String) async throws -> Summary {
        #if DEBUG
        if ProcessInfo.processInfo.arguments.contains("-demo") { return ChatDemo.summary }
        #endif
        let ok = CharacterSet.alphanumerics.union(.init(charactersIn: "-_."))
        return try await get("api/summary/\(chat.addingPercentEncoding(withAllowedCharacters: ok) ?? chat)")
    }
    /// `since` says which question this answers. Older Macs don't send one, so it's left out then.
    func answer(_ chat: String, keys: [String], since: UInt64?) async throws {
        var b: [String: Any] = ["chat": chat, "keys": keys]
        if let since { b["since"] = since }
        try await post("/api/answer", b)
    }
    func stop(_ chat: String) async throws { try await post("/api/stop", ["chat": chat]) }
    func startTask(_ id: String?) async throws {
        let r = try await post("/api/tasks/start", id.map { ["id": $0] } ?? [String: String](), timeout: 30)
        if let e = r.errors.first { throw APIError(message: "Some tasks didn't start. \(e)") }
    }
    @discardableResult
    func doneTask(_ id: String, merge: Bool) async throws -> String? {
        try await post("/api/tasks/done", ["id": id, "merge": merge] as [String: Any], timeout: 30).message
    }
    /// The chat goes on with everything it left undone.
    func continueLeft(_ chat: String) async throws { try await post("/api/tasks/continue", ["chat": chat], timeout: 30) }
    func removeTask(_ id: String) async throws { try await post("/api/tasks/remove", ["id": id]) }
    /// False when the task was saved but didn't start.
    func addTask(title: String, prompt: String, folder: String, agent: String, start: Bool) async throws -> Bool {
        return try await post("/api/tasks/add", ["title": title, "prompt": prompt, "folder": folder, "agent": agent, "start": start] as [String: Any], timeout: 30).started != false || !start
    }
    func continueAll() async throws { try await post("/api/continue-all", [String: String]()) }

    // MARK: news and designs

    struct NewsItem: Decodable, Identifiable, Hashable { let title: String; let url: String; let source: String; let at: Double; let kind: String; let summary: String; var id: String { kind + url + title } }
    struct News: Decodable { let at: Double; let items: [NewsItem]; let live: Bool? }
    /// Your Mac reads the sources, so a fresh read can take a while.
    func news(fresh: Bool) async throws -> News { try await get("api/news" + (fresh ? "?fresh=1" : ""), timeout: 60) }

    struct Design: Decodable, Identifiable, Hashable {
        let id: String; let label: String; let group: String; let request: String; let width: Double
        let part: Bool; let busy: Bool; let error: String; let ready: Bool; let hasBefore: Bool; let at: Double
    }
    struct Designer: Decodable, Identifiable, Hashable { let id: String; let name: String; let agent: String; let color: String }
    struct Designs: Decodable { let designs: [Design]; let designers: [Designer] }
    struct DesignBody: Decodable { let html: String; let before: String?; let width: Double; let part: Bool; let pad: Bool }
    func designs() async throws -> Designs { try await get("/api/designs") }
    func design(_ id: String) async throws -> DesignBody { try await get("api/designs/\(id)", timeout: 30) }
    func makeDesigns(request: String, account: String, count: Int, width: Int, image: String?, like: String?) async throws {
        var b: [String: Any] = ["request": request, "account": account, "count": count, "width": width]
        if let image { b["image"] = image }
        if let like { b["like"] = like }
        try await post("/api/designs/make", b, timeout: 60)
    }
    /// Saves the design in the chat's project. Returns the message to send that chat.
    func keepDesign(_ id: String, chat: String) async throws -> String {
        try await post("/api/designs/keep", ["id": id, "chat": chat]).message ?? ""
    }
    func removeDesign(_ id: String) async throws { try await post("/api/designs/remove", ["id": id]) }

    // MARK: what your chats published

    struct Made: Decodable, Identifiable, Hashable {
        struct Part: Decodable, Hashable { let id: String; let name: String }
        /// No size (0) means a page: as wide as the screen it's on.
        struct Screen: Decodable, Identifiable, Hashable { let file: String; let title: String; let w: Double; let h: Double; let page: String; var id: String { file } }
        struct Note: Decodable, Hashable { let page: String; let text: String; let title: Bool }
        let key: String; let url: String; let title: String; let chatId: String; let chat: String; let account: String; let model: String?
        let at: Double; let canvas: Bool; let live: Bool; let missing: Int
        let pages: [Part]; let boards: [Screen]; let notes: [Note]
        var id: String { key }
    }
    /// The first look goes through your chats' whole logs, which can take a moment.
    func made() async throws -> [Made] { (try await get("/api/made", timeout: 40) as [String: [Made]])["made"] ?? [] }
    /// One of its files, and what kind it is.
    func madeFile(_ key: String, _ path: String) async throws -> (Data, String) {
        #if DEBUG
        if let demo = MadeDemo.file(key, path) { return demo }
        #endif
        var r = try request("api/made/\(key)\(path)")
        r.timeoutInterval = 30
        let (data, head) = try await sendFull(r)
        return (data, head.value(forHTTPHeaderField: "X-Corral-Type") ?? "application/octet-stream")
    }
    /// What to tell a chat about the screens you chose.
    func useMade(_ key: String, files: [String]) async throws -> String {
        #if DEBUG
        if MadeDemo.on { return "I picked these designs: \(files.joined(separator: ", ")). Build them in this project." }
        #endif
        return try await post("/api/made/use", ["key": key, "files": files] as [String: Any]).message ?? ""
    }

    // MARK: plumbing

    private func request(_ path: String) throws -> URLRequest {
        let p = path.hasPrefix("/") ? String(path.dropFirst()) : path
        guard let base, let url = URL(string: p, relativeTo: base) else { throw APIError(message: "Not paired yet.") }
        var r = URLRequest(url: url)
        r.setValue("1", forHTTPHeaderField: "X-Corral")
        r.setValue("application/json", forHTTPHeaderField: "Accept")
        return r
    }

    private func get<T: Decodable>(_ path: String, timeout: Double = 10) async throws -> T {
        var r = try request(path)
        r.timeoutInterval = timeout
        return try JSONDecoder().decode(T.self, from: try await send(r))
    }

    @discardableResult
    private func post(_ path: String, _ body: Any, timeout: Double = 10) async throws -> Reply {
        var r = try request(path)
        r.timeoutInterval = timeout
        r.httpMethod = "POST"
        r.setValue("application/json", forHTTPHeaderField: "Content-Type")
        r.httpBody = try JSONSerialization.data(withJSONObject: body)
        // Only an odd reply is forgiven here; a failed send must reach the caller.
        let data = try await send(r)
        return (try? JSONDecoder().decode(Reply.self, from: data)) ?? Reply()
    }

    private func send(_ r: URLRequest) async throws -> Data { try await sendFull(r).0 }

    private func sendFull(_ r: URLRequest) async throws -> (Data, HTTPURLResponse) {
        let (data, resp): (Data, URLResponse)
        do { (data, resp) = try await session.data(for: r) } catch {
            let ns = error as NSError
            let host = r.url?.host ?? "?"
            let port = r.url?.port.map { ":\($0)" } ?? ""
            // Only these say it never left the phone. Anything else (a lock, a switch of network) may
            // have come after your Mac got it.
            let neverLeft = [NSURLErrorCannotConnectToHost, NSURLErrorCannotFindHost, NSURLErrorDNSLookupFailed, NSURLErrorNotConnectedToInternet, NSURLErrorAppTransportSecurityRequiresSecureConnection].contains(ns.code)
            if r.httpMethod == "POST", !neverLeft {
                throw APIError(message: "Your Mac didn't answer. It may still have done this, so check before you try again.")
            }
            throw APIError(message: "Can't reach your Mac at \(host)\(port). Check that Corral is open and Tailscale is on, on both your Mac and this phone. (\(ns.localizedDescription) [\(ns.code)])")
        }
        let head = resp as? HTTPURLResponse, code = head?.statusCode ?? 0
        guard let head, (200..<300).contains(code) else {
            let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
            let msg = (obj?["error"] as? String) ?? (obj?["message"] as? String)
            if code == 401, r.url?.path != "/api/pair" { NotificationCenter.default.post(name: .corralUnpaired, object: nil) }
            throw APIError(message: msg ?? "Corral answered \(code).")
        }
        return (data, head)
    }
}

extension Notification.Name { static let corralUnpaired = Notification.Name("corralUnpaired") }

#if DEBUG
/// Sample chat for checking layouts in the simulator (launch with -demo). Not in release builds.
enum ChatDemo {
    static let text = """
    You: The checkout total is wrong when a discount code is used. Can you find out why?

    Claude: Found it. `checkout.ts` takes the discount off **after** tax, so the tax is worked out on the full price.

    Here's what I'll change:

    - take the discount off first
    - round once, at the end
    - add a test with a 15% code

    You: Yes, do that

    Claude: Done. The total now matches the receipt, and all 24 tests pass.

    Next I'm checking the cart page, because it uses the same helper.
    """
    /// What the Mac sends for a chat it only knows from its screen.
    static let codex = """
    › Move the session check into its own file

    I'll split `session.rs` so the check can be tested alone.

    • The check is one function now:
      fn is_fresh(s: &Session) -> bool {
          s.seen_at.elapsed() < MAX_AGE
      }

    All 18 tests pass.
    """
    static let shell = """
    mac% ls /usr
    X11  bin  libexec  sbin  standalone
    X11R6  lib  local  share
    mac% cargo test
    running 18 tests
    test result: ok. 18 passed; 0 failed
    mac%
    """
    static let summary = API.Summary(doing: "Checking the cart page for the same mistake", state: "working",
        todos: [.init(content: "Find where the total goes wrong", status: "completed"), .init(content: "Take the discount off before tax", status: "completed"),
                .init(content: "Check the cart page", status: "in_progress"), .init(content: "Write a test", status: "pending")],
        files: [.init(path: "src/checkout.ts", status: "M", added: 24, deleted: 6), .init(path: "tests/checkout.test.ts", status: "A", added: 40, deleted: 0)],
        diff: "diff --git a/src/checkout.ts b/src/checkout.ts\n--- a/src/checkout.ts\n+++ b/src/checkout.ts\n@@ -10,3 +10,3 @@\n const sum = lines.reduce(add, 0)\n-const total = sum * (1 + tax) - discount\n+const total = (sum - discount) * (1 + tax)\n",
        reply: "The discount was taken off **after** tax. I moved it before, and all 24 tests pass.",
        question: .init(question: "Should old orders be corrected too?", header: "Old orders", multiSelect: true,
                        options: [.init(label: "Fix the last 30 days", description: "About 40 orders"), .init(label: "Leave them", description: nil)], since: nil))
}
#endif
