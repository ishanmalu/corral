import SwiftUI
import PhotosUI
import WebKit

/// Ask for a design, look through the options, hold each one against how it looks now, and hand
/// the one you like to a chat. Your Mac makes them on the accounts you already use.
struct DesignsView: View {
    @EnvironmentObject var store: Store
    @State private var all: [API.Design] = []
    @State private var designers: [API.Designer] = []
    @State private var made: [API.Made] = []
    @State private var look: API.Made?
    @State private var error: String?
    @State private var loaded = false
    @State private var request = ""
    @AppStorage("designer") private var account = ""
    @AppStorage("designCount") private var count = 3
    @AppStorage("designWidth") private var width = 390
    @State private var item: PhotosPickerItem?
    @State private var picture: UIImage?
    @State private var busy = false
    @State private var open: API.Design?
    @FocusState private var typing: Bool

    private var groups: [[API.Design]] {
        var out: [[API.Design]] = []
        for d in all { if let i = out.firstIndex(where: { $0[0].group == d.group }) { out[i].append(d) } else { out.append([d]) } }
        return out
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                if !made.isEmpty { fromChats }
                ask
                if let error { Text(error).font(.footnote).foregroundStyle(Color.warn) }
                ForEach(groups, id: \.first!.id) { group($0) }
                if loaded && all.isEmpty && error == nil {
                    Text("Options you make here or in the Design studio on your Mac show up here.").font(.footnote).foregroundStyle(Color.ink2)
                        .frame(maxWidth: .infinity).multilineTextAlignment(.center).padding(.top, 20)
                }
            }
            .padding(.horizontal, 16).padding(.bottom, 24)
        }
        .scrollDismissesKeyboard(.interactively)
        .background(BackdropView())
        .navigationTitle("Design studio").navigationBarTitleDisplayMode(.inline)
        .refreshable { await loadMade(); await load() }
        .task {
            #if DEBUG
            if ProcessInfo.processInfo.arguments.contains("-demo") { all = DesignDemo.list; designers = DesignDemo.who; made = MadeDemo.list; account = "a"; loaded = true; return }
            #endif
            var n = 0
            while !Task.isCancelled { await load(); if n % 5 == 0 { await loadMade() }; n += 1; try? await Task.sleep(for: .seconds(all.contains(where: \.busy) ? 3 : 12)) }
        }
        .onChange(of: item) { _, i in
            Task { if let d = try? await i?.loadTransferable(type: Data.self), let u = UIImage(data: d) { withAnimation(.snappy) { picture = u } } }
        }
        .fullScreenCover(item: $look) { MadeView(made: $0) }
        .sheet(item: $open) { d in
            DesignSheet(options: groups.first { $0.contains { $0.id == d.id } }?.filter(\.ready) ?? [d], start: d.id) { like in
                open = nil
                make(like: like)
            }
        }
    }

    var fromChats: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("From your chats").font(.headline)
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(alignment: .top, spacing: 12) { ForEach(made) { m in MadeCard(made: m) { look = m } } }
            }.scrollClipDisabled()
        }
    }

    var ask: some View {
        VStack(alignment: .leading, spacing: 12) {
            TextField(picture == nil ? "What would you like? A pricing page with three plans…" : "What should change?", text: $request, axis: .vertical)
                .lineLimit(2...6).focused($typing)
            HStack(spacing: 10) {
                if let picture {
                    Image(uiImage: picture).resizable().scaledToFill().frame(width: 44, height: 44).clipShape(RoundedRectangle(cornerRadius: 8))
                    Text("How it looks now").font(.footnote).foregroundStyle(Color.ink2)
                    Spacer()
                    Button("Remove") { self.picture = nil; item = nil }.font(.footnote)
                } else {
                    PhotosPicker(selection: $item, matching: .images) { Label("Add a screenshot", systemImage: "photo.badge.plus").font(.footnote.weight(.medium)) }
                    Spacer()
                }
            }
            Divider()
            HStack {
                Menu {
                    Picker("Designed by", selection: $account) { ForEach(designers) { Text($0.name).tag($0.id) } }
                } label: { Label(designers.first { $0.id == account }?.name ?? "Pick who", systemImage: "person.crop.circle").font(.footnote).lineLimit(1) }
                Spacer()
                Menu {
                    Picker("Size", selection: $width) { Text("Phone").tag(390); Text("Tablet").tag(768); Text("Desktop").tag(1280) }
                } label: { Label(width == 390 ? "Phone" : width == 768 ? "Tablet" : "Desktop", systemImage: width == 390 ? "iphone" : width == 768 ? "ipad" : "desktopcomputer").font(.footnote) }
                Spacer()
                Menu {
                    Picker("Options", selection: $count) { ForEach([2, 3, 4, 6], id: \.self) { Text("\($0) options").tag($0) } }
                } label: { Label("\(count)", systemImage: "square.grid.2x2").font(.footnote) }
            }
            Button { typing = false; make(like: nil) } label: {
                Group { if busy { ProgressView() } else { Text("Make \(count) options") } }.frame(maxWidth: .infinity)
            }
            .buttonStyle(.glassProminent).controlSize(.large)
            .disabled(busy || account.isEmpty || request.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        }
        .padding(14)
        .card()
    }

    func group(_ g: [API.Design]) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(g[0].request).font(.subheadline.weight(.semibold)).lineLimit(2)
            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(spacing: 12) { ForEach(g) { card($0) } }
            }.scrollClipDisabled()
        }
    }

    func card(_ d: API.Design) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Group {
                if d.busy { VStack(spacing: 8) { ProgressView(); Text("Designing…").font(.caption).foregroundStyle(Color.ink2) } }
                else if !d.error.isEmpty { Text(d.error).font(.caption).foregroundStyle(Color.ink2).multilineTextAlignment(.center).padding(12) }
                else { Thumb(id: d.id, width: d.width).allowsHitTesting(false) }
            }
            .frame(width: 180, height: 240)
            .background(Color.card)
            .clipShape(RoundedRectangle(cornerRadius: min(16, Look.current.radius)))
            .overlay(RoundedRectangle(cornerRadius: min(16, Look.current.radius)).strokeBorder(Color.line))
            .contentShape(Rectangle())
            .onTapGesture { if d.ready { open = d } }
            .accessibilityElement(children: .ignore).accessibilityLabel("Design by \(d.label)\(d.busy ? ", being made" : "")").accessibilityAddTraits(.isButton)
            .accessibilityAction { if d.ready { open = d } }
            .contextMenu { Button("Remove", systemImage: "trash", role: .destructive) { Task { await store.act(d.busy ? "Stopped" : "Removed") { try await API.shared.removeDesign(d.id) }; await load() } } }
            Text(d.label).font(.caption).foregroundStyle(Color.ink2).lineLimit(1)
        }.frame(width: 180)
    }

    func make(like: API.Design?) {
        busy = true
        let text = like?.request ?? request
        let who = account
        Task {
            let shot = like == nil ? picture?.dataURI() : nil
            if await store.act("Designing…", { try await API.shared.makeDesigns(request: text, account: who, count: count, width: width, image: shot, like: like?.id) }), like == nil {
                request = ""; picture = nil; item = nil
            }
            await load()
            busy = false
        }
    }

    /// Artifacts are extra: an older Corral on the Mac just doesn't have them.
    func loadMade() async { if let m = try? await API.shared.made(), m != made { withAnimation(.snappy) { made = m } } }

    func load() async {
        do {
            let r = try await API.shared.designs()
            withAnimation(.snappy) { all = r.designs; designers = r.designers }
            if !r.designers.contains(where: { $0.id == account }) { account = r.designers.first?.id ?? "" }
            error = r.designers.isEmpty ? "Add a Claude, Codex or Copilot account in Corral on your Mac first." : nil
            loaded = true
        } catch {
            if !Task.isCancelled { self.error = error.localizedDescription == "Not found." ? "Update Corral on your Mac to design from your phone." : error.localizedDescription }
        }
    }
}

/// Finished designs, fetched once.
@MainActor final class DesignCache {
    static let shared = DesignCache()
    private var got: [String: API.DesignBody] = [:]
    func get(_ id: String) async throws -> API.DesignBody {
        if let b = got[id] { return b }
        #if DEBUG
        if ProcessInfo.processInfo.arguments.contains("-demo") { return DesignDemo.body(id) }
        #endif
        let b = try await API.shared.design(id)
        if got.count > 24 { got.removeAll() }
        got[id] = b
        return b
    }
}

/// The top of a design, small.
struct Thumb: View {
    let id: String; let width: Double
    @State private var body_: API.DesignBody?
    @State private var failed = false
    var body: some View {
        GeometryReader { g in
            if let b = body_ { DesignPage(html: b.html, width: width, box: g.size, scrolls: false) }
        }
        .background(Color.card)
        .overlay {
            if body_ == nil {
                if failed { Label("Couldn't load. Trying again…", systemImage: "wifi.exclamationmark").font(.caption).foregroundStyle(Color.ink2).padding(10).multilineTextAlignment(.center) }
                else { ProgressView() }
            }
        }
        .task(id: id) {
            while !Task.isCancelled && body_ == nil {
                body_ = try? await DesignCache.shared.get(id)
                if body_ == nil { failed = true; try? await Task.sleep(for: .seconds(6)) }
            }
        }
    }
}

/// One design at its real width, scaled to fit the box.
struct DesignPage: View {
    let html: String; let width: Double; let box: CGSize; let scrolls: Bool
    var body: some View {
        let k = max(0.01, min(1, box.width / width))
        StillWeb(html: html, scrolls: scrolls)
            .background { ZStack { Color.card; ProgressView().scaleEffect(1 / k) } }
            .frame(width: width, height: box.height / k)
            .scaleEffect(k, anchor: .topLeading)
            .frame(width: width * k, height: box.height, alignment: .topLeading)
            .frame(width: box.width, height: box.height, alignment: .top)
    }
}

/// Shows generated HTML and nothing more: no scripts, no network, no links.
struct StillWeb: UIViewRepresentable {
    let html: String; let scrolls: Bool
    func makeCoordinator() -> Guard { Guard() }
    func makeUIView(context: Context) -> WKWebView {
        let c = WKWebViewConfiguration()
        c.websiteDataStore = .nonPersistent()
        c.defaultWebpagePreferences.allowsContentJavaScript = false
        let v = WKWebView(frame: .zero, configuration: c)
        v.navigationDelegate = context.coordinator
        v.allowsLinkPreview = false
        v.isOpaque = false
        v.backgroundColor = .white
        v.alpha = 0 // until it's drawn, so it never flashes white
        v.scrollView.isScrollEnabled = scrolls
        v.scrollView.contentInsetAdjustmentBehavior = .never
        return v
    }
    func updateUIView(_ v: WKWebView, context: Context) {
        guard context.coordinator.shown != html else { return }
        context.coordinator.shown = html
        context.coordinator.ended = 0
        v.loadHTMLString(Self.sealed(html), baseURL: nil)
    }
    /// The rule goes right after the doctype, so nothing in the page can come before it.
    static func sealed(_ html: String) -> String {
        let rule = "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:\"><meta name=\"viewport\" content=\"width=device-width\">"
        let t = html.trimmingCharacters(in: .whitespacesAndNewlines)
        if t.lowercased().hasPrefix("<!doctype"), let end = t.firstIndex(of: ">") { return "<!doctype html>" + rule + t[t.index(after: end)...] }
        return "<!doctype html>" + rule + t
    }
    final class Guard: NSObject, WKNavigationDelegate {
        func webView(_ v: WKWebView, didFinish _: WKNavigation!) { UIView.animate(withDuration: 0.2) { v.alpha = 1 } }
        func webView(_ v: WKWebView, didFail _: WKNavigation!, withError _: Error) { v.alpha = 1 }
        func webView(_ v: WKWebView, didFailProvisionalNavigation _: WKNavigation!, withError _: Error) { v.alpha = 1 }
        var shown = ""
        /// iOS ends pages of apps in the background, which leaves them blank: draw it again. Not
        /// forever, in case the page itself is what ends it.
        var ended = 0
        func webViewWebContentProcessDidTerminate(_ v: WKWebView) {
            ended += 1
            if ended <= 5 { v.loadHTMLString(StillWeb.sealed(shown), baseURL: nil) }
        }
        func webView(_ v: WKWebView, decidePolicyFor a: WKNavigationAction) async -> WKNavigationActionPolicy {
            a.navigationType == .other && a.request.url?.absoluteString == "about:blank" ? .allow : .cancel
        }
    }
}

/// Old and new with a bar in the middle: drag it, or tap where you want it.
struct CompareView: View {
    let old: UIImage; let design: API.DesignBody; let box: CGSize
    @State private var at = 0.5
    var body: some View {
        let w = min(box.width, design.width), k = w / design.width
        let pad = design.pad ? 24 * k : 0
        let tall = max((w - pad * 2) * old.size.height / max(1, old.size.width) + pad * 2, box.height)
        ScrollView {
            ZStack(alignment: .topLeading) {
                DesignPage(html: design.html, width: design.width, box: CGSize(width: w, height: tall), scrolls: false).allowsHitTesting(false)
                Image(uiImage: old).resizable().scaledToFit().padding(pad)
                    .frame(width: w, height: tall, alignment: .top).background(.white)
                    .mask(alignment: .leading) { Rectangle().frame(width: w * at) }
                Color.clear.contentShape(Rectangle()).onTapGesture { p in withAnimation(.snappy) { at = p.x / w } }
                Rectangle().fill(.white).frame(width: 3, height: tall).shadow(color: .black.opacity(0.4), radius: 4)
                    .overlay(alignment: .top) {
                        Image(systemName: "chevron.left.chevron.right").font(.footnote.bold()).foregroundStyle(.black)
                            .frame(width: 38, height: 38).background(.white, in: Circle()).shadow(color: .black.opacity(0.3), radius: 6)
                            .offset(y: min(tall, box.height) / 2 - 19)
                    }
                    .frame(width: 48).contentShape(Rectangle())
                    .offset(x: w * at - 24)
                    .highPriorityGesture(DragGesture(minimumDistance: 0, coordinateSpace: .named("cmp")).onChanged { at = min(1, max(0, $0.location.x / w)) })
            }
            .coordinateSpace(name: "cmp")
            .frame(width: w, height: tall)
            .clipped()
            .frame(maxWidth: .infinity)
        }
        .overlay(alignment: .top) {
            HStack { tag("Old").opacity(at > 0.15 ? 1 : 0); Spacer(); tag("New").opacity(at < 0.85 ? 1 : 0) }.padding(8).frame(width: w).allowsHitTesting(false)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Old and new design").accessibilityValue("\(Int(at * 100)) percent old")
        .accessibilityAdjustableAction { at = min(1, max(0, at + ($0 == .increment ? 0.1 : -0.1))) }
    }
    func tag(_ s: String) -> some View {
        Text(s).font(.caption.weight(.semibold)).foregroundStyle(.white).padding(.horizontal, 9).padding(.vertical, 4).background(.black.opacity(0.65), in: Capsule())
    }
}

struct DesignSheet: View {
    @EnvironmentObject var store: Store
    @Environment(\.dismiss) var dismiss
    let options: [API.Design]; let start: String
    let more: (API.Design) -> Void
    @State private var id = ""
    @State private var body_: API.DesignBody?
    @State private var old: UIImage?
    @State private var newOnly = false
    @State private var using = false
    @State private var error: String?

    private var now: API.Design? { options.first { $0.id == (id.isEmpty ? start : id) } }
    private var place: Int { options.firstIndex { $0.id == now?.id } ?? 0 }

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                if old != nil {
                    Picker("Show", selection: $newOnly) { Text("Old and new").tag(false); Text("New only").tag(true) }
                        .pickerStyle(.segmented).padding(.horizontal, 16).padding(.bottom, 10)
                }
                GeometryReader { g in
                    if let b = body_ {
                        if let old, !newOnly { CompareView(old: old, design: b, box: g.size).id(now?.id) }
                        else { DesignPage(html: b.html, width: b.width, box: g.size, scrolls: true).id(now?.id) }
                    } else if let error { Text(error).foregroundStyle(Color.ink2).frame(maxWidth: .infinity, maxHeight: .infinity) }
                    else { ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity) }
                }
                .background(Color.inset)
                HStack(spacing: 10) {
                    Button { step(-1) } label: { Image(systemName: "chevron.left") }.disabled(place == 0).accessibilityLabel("Previous design")
                    Button { step(1) } label: { Image(systemName: "chevron.right") }.disabled(place >= options.count - 1).accessibilityLabel("Next design")
                    Spacer()
                    Button("More like this") { if let now { more(now) } }
                    Button("Use this") { using = true }.buttonStyle(.glassProminent).disabled(body_ == nil)
                }
                .buttonStyle(.glass).padding(.horizontal, 16).padding(.vertical, 12)
            }
            .navigationTitle(options.count > 1 ? "\(place + 1) of \(options.count)" : now?.label ?? "Design").navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
        .interactiveDismissDisabled(old != nil && !newOnly)
        .task(id: now?.id) {
            body_ = nil; old = nil; error = nil
            guard let now else { return }
            do {
                let b = try await DesignCache.shared.get(now.id)
                old = b.before.flatMap(UIImage.init(dataURI:))
                body_ = b
            } catch { if !Task.isCancelled { self.error = error.localizedDescription } }
        }
        .sheet(isPresented: $using) { if let now { UseDesign(footer: "Saves the design in that chat's project, then asks the chat to build it there with the project's own parts.", write: { try await API.shared.keepDesign(now.id, chat: $0) }) { using = false; dismiss() } } }
    }
    func step(_ n: Int) { let i = place + n; if options.indices.contains(i) { id = options[i].id } }
}

/// Which chat builds it, and what it's told. Nothing is sent until you press Send.
struct UseDesign: View {
    @EnvironmentObject var store: Store
    @Environment(\.dismiss) var dismiss
    /// The chat to start on: the one that made it.
    var first = ""
    /// Show the message before it's sent: it has names in it that came from the design.
    var preview = false
    let footer: String
    /// What to tell this chat about the design.
    let write: (String) async throws -> String
    let done: () -> Void
    @State private var chat = ""
    @State private var note = ""
    @State private var busy = false
    /// Already saved for this chat: if only the message fails, trying again won't save a second copy.
    @State private var kept: (chat: String, message: String)?
    private var chats: [ChatRow] { store.chats.filter { !["shell", "ssh", "web", "chat"].contains($0.agent) }.sorted { ($0.lastActive ?? 0) > ($1.lastActive ?? 0) } }
    var body: some View {
        NavigationStack {
            Form {
                Section {
                    if chats.isEmpty { Text("Start a chat on your Mac first.").foregroundStyle(Color.ink2) }
                    Picker("Chat", selection: $chat) { ForEach(chats) { Text("\($0.title) · \($0.folder)").tag($0.id) } }.pickerStyle(.inline).labelsHidden()
                } header: { Text("Which chat builds it?") }
                if preview { Section("What Corral sends") { if let m = kept?.message { Text(m).font(.footnote).foregroundStyle(Color.ink2) } else { ProgressView() } } }
                Section { TextField("Anything to add? (optional)", text: $note, axis: .vertical).lineLimit(2...6) } footer: { Text(footer) }
            }
            .navigationTitle("Use this design").navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel", systemImage: "xmark") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) { Button("Send", systemImage: "arrow.up") { send() }.disabled(chat.isEmpty || busy || (preview && kept?.chat != chat)) }
            }
            .onAppear { if chat.isEmpty { chat = (chats.first { $0.id == first } ?? chats.first)?.id ?? "" } }
        }
        .task(id: chat) {
            guard preview, !chat.isEmpty else { return }
            let to = chat
            do { let m = try await write(to); if to == chat { kept = (to, m) } } catch { if !Task.isCancelled { store.show(error.localizedDescription) } }
        }
        .overlay(alignment: .top) { ToastView() }
        .presentationDetents([.medium, .large]).presentationBackground(Color.card)
    }
    func send() {
        busy = true
        let extra = note.trimmingCharacters(in: .whitespacesAndNewlines)
        let working = store.chats.first { $0.id == chat }?.state != "idle"
        Task {
            let ok = await store.act("Sent to the chat") {
                if kept?.chat != chat { kept = (chat, try await write(chat)) }
                let m = kept?.message ?? ""
                try await API.shared.prompt(chat, extra.isEmpty ? m : m + " " + extra, queue: working)
            }
            busy = false
            if ok { done() }
        }
    }
}

extension UIImage {
    /// Small enough to send, sharp enough to read.
    func dataURI(max side: CGFloat = 1500) -> String? {
        let k = min(1, side / Swift.max(size.width * scale, size.height * scale))
        let to = CGSize(width: size.width * scale * k, height: size.height * scale * k)
        let f = UIGraphicsImageRendererFormat(); f.scale = 1; f.opaque = true
        let j = UIGraphicsImageRenderer(size: to, format: f).jpegData(withCompressionQuality: 0.82) { _ in draw(in: CGRect(origin: .zero, size: to)) }
        return "data:image/jpeg;base64," + j.base64EncodedString()
    }
    convenience init?(dataURI s: String) {
        guard s.hasPrefix("data:image/"), let c = s.range(of: ";base64,"), let d = Data(base64Encoded: String(s[c.upperBound...])) else { return nil }
        self.init(data: d)
    }
}

#if DEBUG
/// Sample designs and news for the simulator (launch with -demo). Not in release builds.
@MainActor enum DesignDemo {
    static let who = [API.Designer(id: "a", name: "This Mac", agent: "claude", color: "#7c9cff")]
    static let list: [API.Design] = [("1", "Georgia,serif", false), ("2", "system-ui", false), ("3", "", true)].map {
        API.Design(id: $0.0, label: "This Mac", group: "g", request: "A calmer menu page with one clear action", width: 390, part: false, busy: $0.2, error: "", ready: !$0.2, hasBefore: true, at: 0)
    }
    static func body(_ id: String) -> API.DesignBody {
        let f = id == "1" ? "Georgia,serif" : "system-ui", bg = id == "1" ? "#f6efe2" : "#12201a", fg = id == "1" ? "#2b2118" : "#e9f5ee"
        let html = "<!doctype html><html><style>body{margin:0;padding:64px 28px;background:\(bg);color:\(fg);font-family:\(f)}h1{font-size:44px;line-height:1.05;margin:0 0 16px}p{font-size:18px;line-height:1.5}a{display:inline-block;margin-top:20px;padding:14px 22px;border-radius:12px;background:\(fg);color:\(bg);text-decoration:none}</style><h1>Good morning, coffee</h1><p>Three roasts today, all from small farms.</p><a href='https://example.com'>Order ahead</a><script>document.body.innerHTML='SCRIPT RAN'</script></html>"
        let old = UIGraphicsImageRenderer(size: CGSize(width: 390, height: 760)).image { c in
            UIColor.white.setFill(); c.fill(CGRect(x: 0, y: 0, width: 390, height: 760))
            ("Menu" as NSString).draw(at: CGPoint(x: 28, y: 60), withAttributes: [.font: UIFont.systemFont(ofSize: 34), .foregroundColor: UIColor.darkGray])
            UIColor.systemBlue.setFill(); c.fill(CGRect(x: 28, y: 130, width: 334, height: 60)); UIColor.systemRed.setFill(); c.fill(CGRect(x: 28, y: 210, width: 334, height: 60))
        }
        return API.DesignBody(html: html, before: old.dataURI(), width: 390, part: false, pad: false)
    }
    static let news = API.News(at: 0, items: [
        API.NewsItem(title: "A sample post about a new model, long enough to wrap onto a second line on a phone.", url: "https://example.com/1", source: "@samplelab", at: Date().timeIntervalSince1970 - 900, kind: "x", summary: ""),
        API.NewsItem(title: "Sample Model 2", url: "https://example.com/2", source: "samplelab", at: Date().timeIntervalSince1970 - 7200, kind: "model", summary: "Text and images, 200k context."),
        API.NewsItem(title: "How we test sample models", url: "https://example.com/3", source: "Sample Blog", at: Date().timeIntervalSince1970 - 90000, kind: "post", summary: "A walk through the tests."),
    ], live: false)
}
#endif
