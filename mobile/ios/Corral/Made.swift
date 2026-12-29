import SwiftUI
import WebKit

extension API.Made { var by: String { [chat, model ?? ""].filter { !$0.isEmpty }.joined(separator: " · ") } }

/// What your chats published on claude.ai, shown from the copy Corral keeps on your Mac: no sign-in and
/// no other app. Look through the screens, open one, tick the ones you like and send them to a chat.
struct MadeView: View {
    @EnvironmentObject var store: Store
    @Environment(\.dismiss) var dismiss
    @Environment(\.openURL) private var openURL
    let made: API.Made
    @State private var chosen: Set<String> = []
    @State private var open: String?
    @State private var using = false

    private var picked: [API.Made.Screen] { made.boards.filter { chosen.contains($0.file) } }

    var body: some View {
        NavigationStack {
            Group {
                if made.boards.count == 1 { MadeScreen(made: made, file: made.boards[0].file) } else { grid }
            }
            .background(BackdropView())
            .navigationTitle(made.title).navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Close", systemImage: "xmark") { dismiss() } }
                ToolbarItem(placement: .primaryAction) { Button("Open on claude.ai", systemImage: "safari") { if let u = URL(string: made.url) { openURL(u) } } }
            }
            .safeAreaInset(edge: .bottom) { bar }
            .navigationDestination(item: $open) { f in
                MadePager(made: made, start: f, chosen: $chosen, use: { using = true })
            }
        }
        .sheet(isPresented: $using) {
            UseDesign(first: made.chatId, preview: true, footer: "Asks the chat to build what you chose, with the project's own parts.", write: { _ in try await API.shared.useMade(made.key, files: (made.boards.count == 1 ? made.boards : picked).map(\.file)) }) { chosen = []; using = false; dismiss() }
        }
        .onAppear { if chosen.isEmpty { chosen = Set(UserDefaults.standard.stringArray(forKey: "chosen-" + made.key) ?? []).intersection(made.boards.map(\.file)) } }
        .onChange(of: chosen) { _, c in UserDefaults.standard.set(c.isEmpty ? nil : Array(c), forKey: "chosen-" + made.key) }
    }

    @ViewBuilder var bar: some View {
        if made.boards.count == 1 || !chosen.isEmpty {
            HStack(spacing: 12) {
                if made.boards.count > 1 { Button("Clear") { withAnimation(.snappy) { chosen = [] } }.buttonStyle(.glass) }
                Button { using = true } label: { Text(chosen.count > 1 ? "Use these \(chosen.count)" : "Use this design").frame(maxWidth: .infinity) }.buttonStyle(.glassProminent)
            }
            .controlSize(.large).padding(.horizontal, 16).padding(.vertical, 8)
            .transition(.move(edge: .bottom).combined(with: .opacity))
        }
    }

    var grid: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 26) {
                Text("\(made.by.isEmpty ? "" : "Made by \(made.by). ")Tap a screen to open it, or tick the ones you like.").font(.footnote).foregroundStyle(Color.ink2)
                if made.missing > 0 { Text("\(made.missing) more on claude.ai: their files were gone before Corral could keep them.").font(.footnote).foregroundStyle(Color.ink2) }
                ForEach(made.pages, id: \.id) { p in
                    let boards = made.boards.filter { $0.page == p.id }
                    if !boards.isEmpty { part(p, boards) }
                }
            }
            .padding(.horizontal, 16).padding(.bottom, 24)
        }
    }

    func part(_ p: API.Made.Part, _ boards: [API.Made.Screen]) -> some View {
        let notes = made.notes.filter { $0.page == p.id }, said = notes.first(where: \.title)?.text, rest = notes.filter { !$0.title }
        return VStack(alignment: .leading, spacing: 10) {
            if made.pages.count > 1, !p.name.isEmpty { Text(p.name).font(.title3.weight(.semibold)) }
            if let said = said.map({ $0.hasPrefix(p.name) ? String($0.dropFirst(p.name.count)).trimmingCharacters(in: CharacterSet(charactersIn: ":.- ")) : $0 }), !said.isEmpty { Text(said.prefix(1).uppercased() + said.dropFirst()).font(.subheadline).foregroundStyle(Color.ink2) }
            if !rest.isEmpty {
                DisclosureGroup("\(rest.count) note\(rest.count == 1 ? "" : "s")") {
                    VStack(alignment: .leading, spacing: 12) { ForEach(rest, id: \.self) { Text($0.text).font(.footnote).frame(maxWidth: .infinity, alignment: .leading) } }.padding(.top, 8)
                }.font(.footnote).tint(Color.ink2)
            }
            // Phone screens two in a row, wide ones one: both big enough to judge.
            let tall = boards.allSatisfy { $0.h > $0.w }
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 14, alignment: .top), count: tall ? 2 : 1), spacing: 20) {
                ForEach(boards) { b in cell(b) }
            }
        }
    }

    func cell(_ b: API.Made.Screen) -> some View {
        let on = chosen.contains(b.file)
        return VStack(alignment: .leading, spacing: 8) {
            Button { open = b.file } label: {
                MadeShot(made: made, screen: b)
                    .clipShape(RoundedRectangle(cornerRadius: 12))
                    .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(on ? Color.accentColor : Color.line, lineWidth: on ? 3 : 1))
            }
            .buttonStyle(.plain).accessibilityLabel("Open \(b.title)")
            Button { withAnimation(.snappy) { toggle(b.file) } } label: {
                HStack(spacing: 8) {
                    Text(b.title).font(.footnote).lineLimit(2).multilineTextAlignment(.leading)
                    Spacer(minLength: 4)
                    Image(systemName: on ? "checkmark.circle.fill" : "circle").font(.title3).foregroundStyle(on ? Color.accentColor : Color.ink2)
                }.frame(minHeight: 32).contentShape(Rectangle())
            }
            .buttonStyle(.plain).accessibilityLabel(b.title).accessibilityValue(on ? "Chosen" : "Not chosen").accessibilityHint("Chooses this screen").accessibilityAddTraits(on ? .isSelected : [])
        }
    }
    func toggle(_ f: String) { if chosen.remove(f) == nil { chosen.insert(f) } }
}

/// One screen at a time, working as it does on claude.ai.
struct MadePager: View {
    let made: API.Made; let start: String
    @Binding var chosen: Set<String>
    let use: () -> Void
    @State private var file = ""
    private var place: Int { made.boards.firstIndex { $0.file == (file.isEmpty ? start : file) } ?? 0 }
    var body: some View {
        let b = made.boards[place], on = chosen.contains(b.file)
        MadeScreen(made: made, file: b.file, moved: { file = $0 })
            // Laid out for one width: a screen of another width gets a page of its own.
            .id(b.w)
            .navigationTitle(b.title).navigationBarTitleDisplayMode(.inline)
            .safeAreaInset(edge: .bottom) {
                HStack(spacing: 10) {
                    Button { file = made.boards[place - 1].file } label: { Image(systemName: "chevron.left") }.disabled(place == 0).accessibilityLabel("Previous screen")
                    Text("\(place + 1) of \(made.boards.count)").font(.footnote).monospacedDigit().foregroundStyle(Color.ink2)
                    Button { file = made.boards[place + 1].file } label: { Image(systemName: "chevron.right") }.disabled(place >= made.boards.count - 1).accessibilityLabel("Next screen")
                    Spacer()
                    Button(on ? "Chosen" : "Choose", systemImage: on ? "checkmark.circle.fill" : "circle") { if chosen.remove(b.file) == nil { chosen.insert(b.file) } }
                    if !chosen.isEmpty { Button(chosen.count > 1 ? "Use \(chosen.count)" : "Use", action: use).buttonStyle(.glassProminent) }
                }
                .buttonStyle(.glass).padding(.horizontal, 16).padding(.vertical, 10)
                // Its own ground: the design behind it can be any colour.
                .background(Color.bg)
            }
    }
}

/// A screen laid out at its own width and fitted to the phone. Pinch to look closer.
struct MadeScreen: View {
    let made: API.Made; let file: String
    var moved: (String) -> Void = { _ in }
    var body: some View {
        MadeWeb(made: made, file: file, moved: moved).background(Color.bg)
            .toolbarBackground(Color.bg, for: .navigationBar).toolbarBackground(.visible, for: .navigationBar)
    }
}

/// A picture of a screen. Drawn once by a web page, which then makes way for its picture: twenty live
/// pages in a list would be slow and hot.
struct MadeShot: View {
    let made: API.Made; let screen: API.Made.Screen
    @State private var image: UIImage?
    private var id: String { "\(made.key)|\(made.at)|\(screen.file)" }
    private var size: CGSize { screen.w > 0 ? CGSize(width: screen.w, height: screen.h) : CGSize(width: 390, height: 560) }
    var body: some View {
        Color.card.aspectRatio(size.width / size.height, contentMode: .fit)
            .overlay {
                if let image { Image(uiImage: image).resizable().scaledToFill().transition(.opacity) }
                else {
                    MadeWeb(made: made, file: screen.file, shot: { i in Self.cache.setObject(i, forKey: id as NSString); withAnimation { image = i } })
                        .allowsHitTesting(false).accessibilityHidden(true)
                    Color.card
                    ProgressView()
                }
            }
            .clipped()
            .task(id: id) { image = Self.cache.object(forKey: id as NSString) }
    }
    static let cache: NSCache<NSString, UIImage> = { let c = NSCache<NSString, UIImage>(); c.countLimit = 40; return c }()
}

/// The card in "From your chats".
struct MadeCard: View {
    let made: API.Made; let open: () -> Void
    var body: some View {
        let b = made.boards[0], tall = b.h >= b.w, wide = tall ? 150 : min(300, 190 * b.w / b.h)
        Button(action: open) {
            VStack(alignment: .leading, spacing: 6) {
                MadeShot(made: made, screen: b)
                    .frame(width: wide).frame(height: 190, alignment: .top).background(Color.card)
                    .clipShape(RoundedRectangle(cornerRadius: min(16, Look.current.radius)))
                    .overlay(RoundedRectangle(cornerRadius: min(16, Look.current.radius)).strokeBorder(Color.line))
                Text(made.title).font(.footnote.weight(.semibold)).lineLimit(2).multilineTextAlignment(.leading)
                Text([made.boards.count > 1 ? "\(made.boards.count) screens" : "", made.chat].filter { !$0.isEmpty }.joined(separator: " · ")).font(.caption).foregroundStyle(Color.ink2).lineLimit(1)
            }.frame(width: wide, alignment: .leading)
        }.buttonStyle(.plain)
    }
}

/// One of its pages. It works as it does on claude.ai, but its files come from your Mac over the paired
/// connection, nothing it stores is kept, and it can't send anything out or go anywhere else.
struct MadeWeb: UIViewRepresentable {
    let made: API.Made; let file: String
    /// A link in it opened another of the screens.
    var moved: (String) -> Void = { _ in }
    /// Set for a picture: called once, when it's drawn.
    var shot: ((UIImage) -> Void)?

    /// The same rule as Design studio's on the Mac (published.rs).
    static let policy = "default-src 'self' 'unsafe-inline' 'unsafe-eval' data: blob: https://fonts.googleapis.com https://fonts.gstatic.com https://cdn.jsdelivr.net https://cdnjs.cloudflare.com https://unpkg.com https://cdn.tailwindcss.com https://code.jquery.com https://cdn.plot.ly; connect-src 'self' data: blob:; form-action 'self'; base-uri 'self'"
    static let scheme = "corral-page"
    /// The policy covers every way to send something out but WebRTC (seal.js on the Mac).
    static let seal = "for (const k of ['RTCPeerConnection','webkitRTCPeerConnection','RTCDataChannel','RTCIceCandidate']) try { Object.defineProperty(self, k, { value: undefined, writable: false, configurable: false }) } catch {}"

    func makeCoordinator() -> Guard { Guard(made) }
    func makeUIView(context: Context) -> WKWebView {
        let c = WKWebViewConfiguration()
        c.websiteDataStore = .nonPersistent()
        c.setURLSchemeHandler(context.coordinator, forURLScheme: Self.scheme)
        c.userContentController.addUserScript(WKUserScript(source: Self.seal, injectionTime: .atDocumentStart, forMainFrameOnly: false))
        // A screen is laid out at the width it was designed for, then fitted: WebKit does both, so all of
        // it is drawn (also the part that's off the phone's screen) and pinching works as it does in Safari.
        let b = made.boards.first { $0.file == file }, w = b?.w ?? 0
        // The screen's own paper ends where the screen does. ":where" lets the page's own colours win.
        let paper = w > 0 && shot == nil ? "const s=document.createElement('style');s.textContent=':where(html){background:\(Look.current.bg)}:where(body){background:#fff;min-height:\(Int(b?.h ?? 0))px}';document.head.prepend(s);" : ""
        let port = w > 0 ? "width=\(Int(w)),minimum-scale=0.05,maximum-scale=6" : "width=device-width,initial-scale=1,maximum-scale=6"
        c.userContentController.addUserScript(WKUserScript(source: "(()=>{const m=document.querySelector('meta[name=viewport]')||document.head.appendChild(document.createElement('meta'));m.name='viewport';m.content='\(port)';\(paper)})()", injectionTime: .atDocumentEnd, forMainFrameOnly: true))
        let v = WKWebView(frame: .zero, configuration: c)
        v.navigationDelegate = context.coordinator
        v.allowsLinkPreview = false
        v.isOpaque = false
        v.backgroundColor = w > 0 && shot == nil ? UIColor(Color.bg) : .white
        v.scrollView.isScrollEnabled = shot == nil
        v.scrollView.contentInsetAdjustmentBehavior = .never
        return v
    }
    func updateUIView(_ v: WKWebView, context: Context) {
        let g = context.coordinator
        g.moved = moved; g.shot = shot
        guard g.file != file || g.made.at != made.at else { return }
        g.made = made; g.file = file; g.ended = 0
        g.load(v)
    }

    @MainActor final class Guard: NSObject, WKNavigationDelegate, WKURLSchemeHandler {
        var made: API.Made, file = "", ended = 0
        var moved: (String) -> Void = { _ in }
        var shot: ((UIImage) -> Void)?
        private var jobs: [ObjectIdentifier: Task<Void, Never>] = [:]
        private var folder: String { made.canvas ? "/project/" : "/" }
        init(_ m: API.Made) { made = m }

        func load(_ v: WKWebView) {
            var u = URLComponents()
            u.scheme = MadeWeb.scheme; u.host = made.key.lowercased(); u.path = folder + file
            if let url = u.url { v.load(URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData)) }
        }

        func webView(_ v: WKWebView, start t: WKURLSchemeTask) {
            guard let u = t.request.url, u.host() == made.key.lowercased() else { return t.didFailWithError(URLError(.unsupportedURL)) }
            let id = ObjectIdentifier(t), key = made.key
            jobs[id] = Task {
                let got = try? await API.shared.madeFile(key, u.path(percentEncoded: true))
                // Stopped meanwhile: WebKit raises an error if it's answered after that.
                guard !Task.isCancelled, jobs.removeValue(forKey: id) != nil else { return }
                let head = ["Content-Type": got?.1 ?? "text/plain", "Content-Security-Policy": MadeWeb.policy, "X-Content-Type-Options": "nosniff", "Cache-Control": "no-store"]
                guard let r = HTTPURLResponse(url: u, statusCode: got == nil ? 404 : 200, httpVersion: "HTTP/1.1", headerFields: head) else { return t.didFailWithError(URLError(.badServerResponse)) }
                t.didReceive(r); t.didReceive(got?.0 ?? Data()); t.didFinish()
            }
        }
        func webView(_ v: WKWebView, stop t: WKURLSchemeTask) { jobs.removeValue(forKey: ObjectIdentifier(t))?.cancel() }

        func webView(_ v: WKWebView, decidePolicyFor a: WKNavigationAction) async -> WKNavigationActionPolicy {
            guard let u = a.request.url else { return .cancel }
            if u.scheme == MadeWeb.scheme { return u.host() == made.key.lowercased() ? .allow : .cancel }
            return ["about", "blob", "data"].contains(u.scheme ?? "") ? .allow : .cancel
        }
        func webView(_ v: WKWebView, didFinish _: WKNavigation!) {
            if let p = v.url?.path(percentEncoded: false), p.hasPrefix(folder) {
                let f = String(p.dropFirst(folder.count))
                if f != file, made.boards.contains(where: { $0.file == f }) { file = f; moved(f) }
            }
            guard shot != nil else { return }
            Task {
                // Drawn, with its fonts and pictures in.
                _ = try? await v.callAsyncJavaScript("""
                for (let i = 0; i < 60; i++) { const d = document.querySelector('#dc-root'); if (d ? d.childNodes.length : !document.querySelector('x-dc')) break; await new Promise(r => setTimeout(r, 50)); }
                const late = new Promise(r => setTimeout(r, 4000));
                await Promise.race([late, document.fonts.ready.then(() => Promise.all([...document.images].map(i => i.decode().catch(() => {}))))]);
                await new Promise(r => setTimeout(r, 250));
                """, contentWorld: .defaultClient)
                let c = WKSnapshotConfiguration()
                c.snapshotWidth = NSNumber(value: Double(v.bounds.width))
                if let i = try? await v.takeSnapshot(configuration: c) { shot?(i) }
            }
        }
        /// iOS ends pages of apps in the background, which leaves them blank: draw it again, but not
        /// forever, in case the page itself is what ends it.
        func webViewWebContentProcessDidTerminate(_ v: WKWebView) { ended += 1; if ended <= 5 { load(v) } }
    }
}

#if DEBUG
/// Sample artifacts for the simulator (launch with -demo). Not in release builds.
enum MadeDemo {
    /// A folder of artifacts written by Corral's engine (its `real_log` test), to try real ones.
    static let folder = ProcessInfo.processInfo.environment["MADE_DIR"]
    static var on: Bool { ProcessInfo.processInfo.arguments.contains("-demo") }
    static let list: [API.Made] = {
        if let folder, let d = try? Data(contentsOf: URL(fileURLWithPath: folder + "/list.json")), let l = try? JSONDecoder().decode([API.Made].self, from: d) { return l }
        return [.init(key: "DEMO12345", url: "https://claude.ai", title: "Menu page options", chatId: "1", chat: "Demo chat", account: "This Mac", model: "Opus 5.6", at: 1, canvas: true, live: false, missing: 0,
                      pages: [.init(id: "", name: "")],
                      boards: [("Calm", 390.0, 844.0), ("Bold", 390, 844), ("Desktop", 1280, 800)].map { .init(file: $0.0 + ".dc.html", title: $0.0, w: $0.1, h: $0.2, page: "") },
                      notes: [.init(page: "", text: "Pick the one you like", title: true)])]
    }()
    static func file(_ key: String, _ path: String) -> (Data, String)? {
        guard on else { return nil }
        if let folder {
            let p = path.removingPercentEncoding ?? path
            guard let d = try? Data(contentsOf: URL(fileURLWithPath: "\(folder)/\(key)\(p)")) else { return (Data(), "text/plain") }
            return (d, p.hasSuffix(".html") ? "text/html; charset=utf-8" : p.hasSuffix(".js") ? "text/javascript; charset=utf-8" : "image/png")
        }
        let bold = path.contains("Bold")
        return (Data("<!doctype html><body style='margin:0;padding:64px 28px;font:18px system-ui;background:\(bold ? "#12201a;color:#e9f5ee" : "#f6efe2;color:#2b2118")'><h1>Good morning, coffee</h1><p>Three roasts today, all from small farms.</p><a href='\(bold ? "Calm" : "Bold").dc.html'>See the other one</a>".utf8), "text/html; charset=utf-8")
    }
}
#endif
