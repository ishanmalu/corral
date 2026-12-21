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
}

struct APIError: LocalizedError { let message: String; var errorDescription: String? { message } }

private struct Reply: Decodable { let ok: Bool?; let message: String? }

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

    func logout() async {
        try? await post("/api/logout", [String: String]())
        if let base { HTTPCookieStorage.shared.cookies(for: base)?.forEach(HTTPCookieStorage.shared.deleteCookie) }
        self.base = nil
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
    func runAgent(_ id: String) async throws { try await post("/api/agents/run", ["id": id]) }
    func folders() async throws -> [String] { (try await get("/api/folders") as [String: [String]])["folders"] ?? [] }

    struct Live: Decodable { let changed: Bool; let rev: String; let text: String? }
    func live(_ chat: String, rev: String?) async throws -> Live {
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
        try await post("/api/prompt", ["chat": chat, "text": text, "queue": queue] as [String: Any])
    }
    struct Summary: Decodable {
        struct Todo: Decodable, Hashable { let content: String; let status: String }
        struct File: Decodable, Hashable { let path: String; let status: String; let added: Int; let deleted: Int }
        struct Option: Decodable, Hashable { let label: String; let description: String? }
        struct Question: Decodable { let question: String; let header: String?; let multiSelect: Bool?; let options: [Option] }
        let doing: String?; let state: String; let todos: [Todo]; let files: [File]; let diff: String; let reply: String?; let question: Question?
    }
    func summary(_ chat: String) async throws -> Summary {
        let ok = CharacterSet.alphanumerics.union(.init(charactersIn: "-_."))
        return try await get("api/summary/\(chat.addingPercentEncoding(withAllowedCharacters: ok) ?? chat)")
    }
    func answer(_ chat: String, keys: [String]) async throws { try await post("/api/answer", ["chat": chat, "keys": keys] as [String: Any]) }
    func stop(_ chat: String) async throws { try await post("/api/stop", ["chat": chat]) }
    func startTask(_ id: String?) async throws { try await post("/api/tasks/start", id.map { ["id": $0] } ?? [String: String]()) }
    @discardableResult
    func doneTask(_ id: String, merge: Bool) async throws -> String? {
        try await post("/api/tasks/done", ["id": id, "merge": merge] as [String: Any]).message
    }
    func addTask(title: String, prompt: String, folder: String, agent: String, start: Bool) async throws {
        try await post("/api/tasks/add", ["title": title, "prompt": prompt, "folder": folder, "agent": agent, "start": start] as [String: Any])
    }
    func continueAll() async throws { try await post("/api/continue-all", [String: String]()) }

    // MARK: plumbing

    private func request(_ path: String) throws -> URLRequest {
        let p = path.hasPrefix("/") ? String(path.dropFirst()) : path
        guard let base, let url = URL(string: p, relativeTo: base) else { throw APIError(message: "Not paired yet.") }
        var r = URLRequest(url: url)
        r.setValue("1", forHTTPHeaderField: "X-Corral")
        r.setValue("application/json", forHTTPHeaderField: "Accept")
        return r
    }

    private func get<T: Decodable>(_ path: String) async throws -> T {
        try JSONDecoder().decode(T.self, from: try await send(try request(path)))
    }

    @discardableResult
    private func post(_ path: String, _ body: Any) async throws -> Reply {
        var r = try request(path)
        r.httpMethod = "POST"
        r.setValue("application/json", forHTTPHeaderField: "Content-Type")
        r.httpBody = try JSONSerialization.data(withJSONObject: body)
        return (try? JSONDecoder().decode(Reply.self, from: try await send(r))) ?? Reply(ok: true, message: nil)
    }

    private func send(_ r: URLRequest) async throws -> Data {
        let (data, resp): (Data, URLResponse)
        do { (data, resp) = try await session.data(for: r) } catch {
            let ns = error as NSError
            let host = r.url?.host ?? "?"
            let port = r.url?.port.map { ":\($0)" } ?? ""
            throw APIError(message: "Can't reach your Mac at \(host)\(port). Check Corral is open and your phone is on the same Wi-Fi or Tailscale. (\(ns.localizedDescription) [\(ns.code)])")
        }
        let code = (resp as? HTTPURLResponse)?.statusCode ?? 0
        guard (200..<300).contains(code) else {
            let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
            let msg = (obj?["error"] as? String) ?? (obj?["message"] as? String)
            if code == 401, r.url?.path != "/api/pair" { NotificationCenter.default.post(name: .corralUnpaired, object: nil) }
            throw APIError(message: msg ?? "Corral answered \(code).")
        }
        return data
    }
}

extension Notification.Name { static let corralUnpaired = Notification.Name("corralUnpaired") }
