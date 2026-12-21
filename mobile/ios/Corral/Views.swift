import SwiftUI
import VisionKit

@main
struct CorralApp: App {
    @StateObject private var store = Store()
    @Environment(\.scenePhase) private var phase
    @State private var intro = true
    @AppStorage("look") private var look = Look.corral.rawValue
    init() { NotificationActions.shared.register() }

    var body: some Scene {
        WindowGroup {
            Group {
                if store.paired { MainView() } else { PairView() }
            }
            .environmentObject(store)
            .tint(.accentC)
            .preferredColorScheme((Look(rawValue: look) ?? .corral).scheme)
            .fontDesign((Look(rawValue: look) ?? .corral).design)
            // Rebuild every view so the palette, which reads the saved look, switches at once.
            .id(look)
            .overlay(alignment: .top) { ToastView() .environmentObject(store) }
            .overlay { if intro { IntroView { intro = false }.transition(.opacity) } }
        }
        .onChange(of: phase) { _, p in
            if p == .active { store.start() } else { store.stop() }
        }
    }
}

// MARK: - Shared bits

struct ToastView: View {
    @EnvironmentObject var store: Store
    var body: some View {
        if let t = store.toast {
            Text(t)
                .font(.subheadline.weight(.medium))
                .padding(.horizontal, 16).padding(.vertical, 10)
                .glassEffect(.regular, in: Capsule())
                .overlay(Capsule().stroke(Color.line))
                .padding(.top, 8)
                .transition(.move(edge: .top).combined(with: .opacity))
                .accessibilityAddTraits(.updatesFrequently)
        }
    }
}

struct StateDot: View {
    let state: String
    @State private var pulse = false
    var color: Color { state == "working" ? .working : state == "waiting" ? .waiting : .secondary.opacity(0.5) }
    var body: some View {
        Circle().fill(color).frame(width: 8, height: 8)
            .overlay(Circle().stroke(color.opacity(0.5), lineWidth: 6).scaleEffect(pulse ? 1.6 : 0.6).opacity(pulse ? 0 : 0.8).opacity(state == "idle" ? 0 : 1))
            // Only live chats pulse: an endless animation per idle row costs battery for nothing.
            .onAppear { if state != "idle" { withAnimation(.easeOut(duration: 1.4).repeatForever(autoreverses: false)) { pulse = true } } }
            .onChange(of: state) { _, s in
                if s == "idle" { withAnimation(.default) { pulse = false } }
                else { withAnimation(.easeOut(duration: 1.4).repeatForever(autoreverses: false)) { pulse = true } }
            }
            .accessibilityLabel(state)
    }
}

struct Pill: View {
    let text: String; var color: Color = .secondary
    var body: some View {
        Text(text).font(.caption2.weight(.semibold)).padding(.horizontal, 7).padding(.vertical, 3)
            .foregroundStyle(color).background(color.opacity(0.14), in: Capsule())
    }
}

struct Meter: View {
    let label: String; let win: Win?
    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(label).font(.caption).foregroundStyle(.secondary)
                Spacer()
                Text(win.map { "\(Int($0.used))%" } ?? "0%").font(.caption.monospacedDigit()).contentTransition(.numericText()).animation(.snappy, value: win?.used)
            }
            GeometryReader { g in
                let u = min(max((win?.used ?? 0) / 100, 0), 1)
                ZStack(alignment: .leading) {
                    Capsule().fill(Color.line)
                    Capsule().fill(u > 0.85 ? Color.red : u > 0.6 ? Color.waiting : Color.accentC).frame(width: g.size.width * u)
                }
            }.frame(height: 6)
            if let r = win?.resetsAt, r > 0 { Text("resets \(relative(r))").font(.caption2).foregroundStyle(.tertiary) }
        }
    }
}

// MARK: - Pairing

struct PairView: View {
    @EnvironmentObject var store: Store
    @State private var link = ""
    @State private var busy = false
    @State private var scanning = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                VStack(alignment: .leading, spacing: 10) {
                    Image(systemName: "circle.dotted.circle").font(.system(size: 44, weight: .light)).foregroundStyle(Color.accentC)
                    Text("Corral").font(.largeTitle.bold())
                    Text("Your coding agents, in your pocket. Approve requests, send prompts, run tasks and watch progress on your Mac.")
                        .foregroundStyle(.secondary)
                }.padding(.top, 40)

                VStack(alignment: .leading, spacing: 14) {
                    step(1, "On your Mac, open Corral › Settings › Phone and turn it on.")
                    step(2, "Use your Tailscale address to connect from anywhere, or your Mac's Wi-Fi address at home.")
                    step(3, "Scan the QR code, or copy the link and paste it here.")
                }
                .padding(16).background(Color.card, in: RoundedRectangle(cornerRadius: 16)).overlay(RoundedRectangle(cornerRadius: 16).stroke(Color.line))

                if DataScannerViewController.isSupported {
                    Button { scanning = true } label: {
                        Label("Scan QR code", systemImage: "qrcode.viewfinder").frame(maxWidth: .infinity).padding(.vertical, 6)
                    }.buttonStyle(.borderedProminent).controlSize(.large)
                }

                VStack(spacing: 10) {
                    TextField("http://100.x.x.x:7428/#pair=…", text: $link)
                        .font(.callout.monospaced()).textInputAutocapitalization(.never).autocorrectionDisabled()
                        .keyboardType(.URL).submitLabel(.go)
                        .onSubmit { guard !link.isEmpty else { return }; Task { busy = true; await store.pair(link); busy = false } }
                        .padding(12).background(Color.card, in: RoundedRectangle(cornerRadius: 12))
                        .overlay(RoundedRectangle(cornerRadius: 12).stroke(Color.line))
                    HStack {
                        Button { if let s = UIPasteboard.general.string { link = s } } label: { Label("Paste", systemImage: "doc.on.clipboard") }
                            .buttonStyle(.bordered)
                        Spacer()
                        Button { Task { busy = true; await store.pair(link); busy = false } } label: {
                            if busy { ProgressView() } else { Text("Connect").bold().foregroundStyle(.black) }
                        }
                        .buttonStyle(.borderedProminent).disabled(link.isEmpty || busy)
                    }
                }

                if let e = store.error {
                    Label(e, systemImage: "exclamationmark.triangle.fill").font(.footnote).foregroundStyle(.orange)
                }
                Text("Nothing goes through a server: your phone talks straight to your Mac. The link works once, then your phone gets its own key you can revoke from the Mac.")
                    .font(.footnote).foregroundStyle(.tertiary)
            }
            .padding(24)
        }
        .scrollDismissesKeyboard(.interactively)
        .background(Color.bg.ignoresSafeArea())
        .sheet(isPresented: $scanning) {
            QRScanner { code in
                scanning = false
                link = code
                Task { busy = true; await store.pair(code); busy = false }
            }
            .ignoresSafeArea()
        }
    }

    func step(_ n: Int, _ t: String) -> some View {
        HStack(alignment: .top, spacing: 12) {
            Text("\(n)").font(.caption.bold()).frame(width: 22, height: 22).background(Color.accentC.opacity(0.18), in: Circle()).foregroundStyle(Color.accentC)
            Text(t).font(.subheadline)
        }
    }
}

struct QRScanner: UIViewControllerRepresentable {
    let found: (String) -> Void
    func makeUIViewController(context: Context) -> DataScannerViewController {
        let v = DataScannerViewController(recognizedDataTypes: [.barcode(symbologies: [.qr])], isHighlightingEnabled: true)
        v.delegate = context.coordinator
        try? v.startScanning()
        return v
    }
    func updateUIViewController(_ v: DataScannerViewController, context: Context) {}
    func makeCoordinator() -> C { C(found) }
    final class C: NSObject, DataScannerViewControllerDelegate {
        let found: (String) -> Void; var done = false
        init(_ f: @escaping (String) -> Void) { found = f }
        func dataScanner(_ s: DataScannerViewController, didAdd items: [RecognizedItem], allItems: [RecognizedItem]) {
            for case .barcode(let b) in items { if let v = b.payloadStringValue, API.parsePairing(v) != nil, !done { done = true; found(v) } }
        }
    }
}

// MARK: - Main

struct MainView: View {
    @EnvironmentObject var store: Store
    @State private var tab = 0
    var body: some View {
        TabView(selection: $tab) {
            Tab("Now", systemImage: "bolt.fill", value: 0) { NowView(tab: $tab) }
                .badge(store.approvals.count)
            Tab("Chats", systemImage: "bubble.left.and.bubble.right.fill", value: 1) { ChatsView() }
            Tab("Brain", systemImage: "point.3.filled.connected.trianglepath.dotted", value: 2) { BrainView() }
            Tab("Tasks", systemImage: "checklist", value: 3) { TasksView() }
            Tab("Usage", systemImage: "gauge.with.dots.needle.67percent", value: 4) { AccountView() }
        }
        .tabBarMinimizeBehavior(.onScrollDown)
        .sensoryFeedback(.selection, trigger: tab)
        .onAppear { store.start() }
    }
}

/// A soft tinted backdrop so the glass has something to refract.
struct BackdropView: View {
    var body: some View {
        let look = Look.current
        ZStack {
            Color.bg
            switch look {
            case .glass, .glassLight:
                // Soft colour blobs for the glass to bend, like the Mac's Liquid Glass wallpaper.
                RadialGradient(colors: [Color(hex: "#7aa7ff").opacity(look.light ? 0.45 : 0.30), .clear], center: .topLeading, startRadius: 0, endRadius: 460)
                RadialGradient(colors: [Color(hex: "#ff8fc8").opacity(look.light ? 0.35 : 0.22), .clear], center: .bottomTrailing, startRadius: 0, endRadius: 420)
                RadialGradient(colors: [Color(hex: "#7fe3d0").opacity(look.light ? 0.30 : 0.15), .clear], center: .center, startRadius: 0, endRadius: 300)
            case .nokia:
                // LCD pixel grid.
                Canvas { ctx, size in
                    var p = Path()
                    stride(from: 0.0, to: size.width, by: 3).forEach { p.addRect(CGRect(x: $0, y: 0, width: 0.5, height: size.height)) }
                    stride(from: 0.0, to: size.height, by: 3).forEach { p.addRect(CGRect(x: 0, y: $0, width: size.width, height: 0.5)) }
                    ctx.fill(p, with: .color(Color(hex: "#1b2410").opacity(0.06)))
                }
            case .vintage, .win95:
                EmptyView()
            default:
                RadialGradient(colors: [Color.accentC.opacity(0.16), .clear], center: .topLeading, startRadius: 0, endRadius: 420)
                RadialGradient(colors: [Color.working.opacity(0.07), .clear], center: .bottomTrailing, startRadius: 0, endRadius: 380)
            }
        }.ignoresSafeArea()
    }
}

struct SectionHeader: View {
    let title: String; var count: Int? = nil; var trailing: AnyView? = nil
    var body: some View {
        HStack(spacing: 6) {
            Text(title).font(.subheadline.weight(.semibold)).foregroundStyle(.secondary)
            if let count { Text("\(count)").font(.caption.weight(.bold)).foregroundStyle(.tertiary).contentTransition(.numericText()) }
            Spacer()
            trailing
        }
        .padding(.horizontal, 4).padding(.top, 6)
    }
}

struct ConnectionBanner: View {
    @EnvironmentObject var store: Store
    @State private var open = false
    @State private var retrying = false
    var body: some View {
        if let e = store.error {
            let head = e.components(separatedBy: ". ").first ?? e
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 10) {
                    Image(systemName: "wifi.exclamationmark").foregroundStyle(.orange)
                    Text(head).font(.footnote.weight(.medium)).lineLimit(2)
                    Spacer(minLength: 4)
                    Button { retrying = true; Task { await store.refresh(); retrying = false } } label: {
                        if retrying { ProgressView().controlSize(.small) } else { Text("Retry").font(.footnote.bold()) }
                    }.buttonStyle(.glass).controlSize(.small)
                }
                if open { Text(e).font(.caption).foregroundStyle(.secondary).textSelection(.enabled) }
            }
            .padding(12)
            .glassEffect(.regular.tint(Color.orange.opacity(0.18)), in: RoundedRectangle(cornerRadius: 18))
            .onTapGesture { withAnimation(.snappy) { open.toggle() } }
            .transition(.move(edge: .top).combined(with: .opacity))
        }
    }
}

// MARK: Now

struct NowView: View {
    @EnvironmentObject var store: Store
    @Binding var tab: Int
    var greeting: String {
        let h = Calendar.current.component(.hour, from: .now)
        return h < 5 ? "Late night" : h < 12 ? "Good morning" : h < 18 ? "Good afternoon" : "Good evening"
    }
    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    ConnectionBanner()
                    if store.state == nil && store.error == nil {
                        HStack(spacing: 10) { ProgressView(); Text("Connecting to your Mac…").foregroundStyle(.secondary) }
                            .frame(maxWidth: .infinity).padding(.vertical, 30)
                    }
                    if store.state != nil {
                        stats
                        usageStrip
                    }
                    if !store.approvals.isEmpty {
                        SectionHeader(title: "Needs you", count: store.approvals.count)
                        ForEach(store.approvals) { ApprovalCard(a: $0).transition(.asymmetric(insertion: .scale(scale: 0.95).combined(with: .opacity), removal: .move(edge: .trailing).combined(with: .opacity))) }
                    }
                    if !store.working.isEmpty {
                        SectionHeader(title: "Working", count: store.working.count)
                        ForEach(store.working) { c in
                            NavigationLink(value: c) {
                                VStack(spacing: 8) {
                                    ChatRowView(c: c)
                                    if let a = store.activity.first(where: { $0.chatId == c.id }) { ActivityStrip(a: a) }
                                }
                                .padding(12)
                                .glassEffect(.regular.tint(Color(hex: c.color).opacity(0.12)).interactive(), in: RoundedRectangle(cornerRadius: 22))
                            }.buttonStyle(.plain)
                        }
                    }
                    if store.state != nil, store.approvals.isEmpty, store.working.isEmpty {
                        HStack(spacing: 12) {
                            Image(systemName: "checkmark.seal.fill").font(.title2).foregroundStyle(Color.working)
                            VStack(alignment: .leading, spacing: 2) {
                                Text("All quiet").font(.subheadline.weight(.semibold))
                                Text(store.chats.isEmpty ? "Start a chat on your Mac or add a task." : "No agent is working or waiting on you.")
                                    .font(.caption).foregroundStyle(.secondary)
                            }
                            Spacer()
                            Button { tab = 3 } label: { Image(systemName: "plus") }.buttonStyle(.glass).accessibilityLabel("Add a task")
                        }
                        .padding(14)
                        .glassEffect(.regular, in: RoundedRectangle(cornerRadius: 22))
                    }
                    let recent = Array(store.chats.filter { $0.state == "idle" }.sorted { ($0.lastActive ?? 0) > ($1.lastActive ?? 0) }.prefix(6))
                    if !recent.isEmpty {
                        SectionHeader(title: "Recent", trailing: AnyView(Button("All") { tab = 1 }.font(.caption.bold())))
                        VStack(spacing: 0) {
                            ForEach(Array(recent.enumerated()), id: \.element.id) { i, c in
                                NavigationLink(value: c) { ChatRowView(c: c).padding(.horizontal, 12).padding(.vertical, 10).contentShape(Rectangle()) }
                                    .buttonStyle(.plain)
                                if i < recent.count - 1 { Divider().padding(.leading, 56) }
                            }
                        }
                        .glassEffect(.regular, in: RoundedRectangle(cornerRadius: 22))
                    }
                }
                .padding(.horizontal, 16).padding(.bottom, 24)
                .animation(.snappy, value: store.approvals.map(\.id))
                .animation(.snappy, value: store.working.map(\.id))
            }
            .background(BackdropView())
            .navigationTitle(greeting)
            .navigationDestination(for: ChatRow.self) { ChatDetail(chatId: $0.id) }
            .refreshable { await store.refresh() }
        }
    }

    var stats: some View {
        GlassEffectContainer(spacing: 10) {
            HStack(spacing: 10) {
                stat("\(store.approvals.count)", "Needs you", "hand.raised.fill", store.approvals.isEmpty ? .secondary : .waiting) { }
                stat("\(store.working.count)", "Working", "bolt.fill", store.working.isEmpty ? .secondary : .working) { tab = 2 }
                stat("\(store.tasks.count)", "Tasks", "checklist", .accentC) { tab = 3 }
            }
        }
    }
    func stat(_ n: String, _ label: String, _ icon: String, _ c: Color, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(n).font(.title3.weight(.bold).monospacedDigit()).contentTransition(.numericText())
                    Spacer()
                    Image(systemName: icon).font(.footnote.weight(.semibold)).foregroundStyle(c)
                }
                Text(label).font(.caption).foregroundStyle(.secondary)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(12)
            .glassEffect(.regular.tint(c == .secondary ? .clear : c.opacity(0.14)).interactive(), in: RoundedRectangle(cornerRadius: 20))
        }.buttonStyle(.plain)
    }

    @ViewBuilder var usageStrip: some View {
        let u = store.state?.usage ?? []
        if !u.isEmpty {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    ForEach(u) { x in
                        Button { tab = 4 } label: {
                            HStack(spacing: 8) {
                                Ring(value: (x.session?.used ?? 0) / 100, color: Color(hex: x.color), size: 26, line: 4)
                                VStack(alignment: .leading, spacing: 0) {
                                    Text(x.account).font(.caption.weight(.semibold)).lineLimit(1)
                                    Text("\(Int(x.session?.used ?? 0))% · week \(Int(x.weekly?.used ?? 0))%").font(.caption2.monospacedDigit()).foregroundStyle(.secondary)
                                }
                            }
                            .padding(.leading, 8).padding(.trailing, 12).padding(.vertical, 7)
                            .glassEffect(.regular.interactive(), in: Capsule())
                        }.buttonStyle(.plain)
                    }
                }
                .padding(.vertical, 2)
            }
            .scrollClipDisabled()
        }
    }
}

struct Ring: View {
    let value: Double; let color: Color; var size: CGFloat = 44; var line: CGFloat = 6
    var body: some View {
        let v = min(max(value, 0), 1)
        let c = v > 0.85 ? Color.red : v > 0.6 ? Color.waiting : color
        ZStack {
            Circle().stroke(Color.line, lineWidth: line)
            Circle().trim(from: 0, to: v).stroke(c, style: StrokeStyle(lineWidth: line, lineCap: .round)).rotationEffect(.degrees(-90))
        }
        .frame(width: size, height: size)
        .animation(.spring(response: 0.6, dampingFraction: 0.8), value: v)
    }
}

struct ApprovalCard: View {
    @EnvironmentObject var store: Store
    let a: Approval
    @State private var busy = false
    @State private var expanded = false
    @State private var decided = 0
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 10) {
                if let c = store.chats.first(where: { $0.id == a.chatId }) { AgentBadge(agent: c.agent, provider: c.provider, size: 28, color: c.color) }
                else { Circle().fill(Color(hex: a.color)).frame(width: 8, height: 8) }
                VStack(alignment: .leading, spacing: 1) {
                    Text(a.title).font(.subheadline.weight(.semibold)).lineLimit(1)
                    Text("\(a.account) · \(a.folder)").font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
                Spacer()
                if !a.tool.isEmpty { Pill(text: a.tool, color: .waiting) }
            }
            Text(a.detail.isEmpty ? a.message : a.detail)
                .font(.caption.monospaced()).lineLimit(expanded ? nil : 4)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(10)
                .background(Color.inset, in: RoundedRectangle(cornerRadius: 12))
                .onTapGesture { withAnimation(.snappy) { expanded.toggle() } }
            HStack(spacing: 8) {
                NavigationLink(value: store.chats.first { $0.id == a.chatId } ?? ChatRow(id: a.chatId, title: a.title, account: a.account, color: a.color, agent: "", folder: a.folder, state: "waiting", running: true, queue: nil, pausedUntil: nil, lastActive: nil)) {
                    Image(systemName: "text.bubble")
                }.buttonStyle(.glass).accessibilityLabel("Open chat")
                Button(role: .destructive) { decide(false) } label: { Text("Deny").frame(maxWidth: .infinity) }
                    .buttonStyle(.glass).foregroundStyle(.primary)
                Button { decide(true) } label: { Text("Allow").bold().frame(maxWidth: .infinity) }
                    .buttonStyle(.glassProminent).tint(.working)
            }
            .disabled(busy).controlSize(.large)
        }
        .padding(14)
        .glassEffect(.regular.tint(Color.waiting.opacity(0.14)), in: RoundedRectangle(cornerRadius: 24))
        .sensoryFeedback(.success, trigger: decided)
    }
    func decide(_ allow: Bool) {
        busy = true
        Task {
            if await store.act(allow ? "Allowed" : "Denied", { try await API.shared.approve(a, allow: allow) }) { decided += 1 }
            busy = false
        }
    }
}

/// One chat: account-coloured agent logo with its state, title, account · folder, and time.
struct ChatRowView: View {
    let c: ChatRow
    var body: some View {
        HStack(spacing: 12) {
            AgentBadge(agent: c.agent, provider: c.provider, size: 32, color: c.color)
                .overlay(alignment: .bottomTrailing) { if c.state != "idle" { StateDot(state: c.state).padding(2).background(.ultraThinMaterial, in: Circle()).offset(x: 4, y: 4) } }
            VStack(alignment: .leading, spacing: 2) {
                Text(c.title).font(.subheadline.weight(.medium)).lineLimit(1)
                HStack(spacing: 5) {
                    Circle().fill(Color(hex: c.color)).frame(width: 6, height: 6)
                    Text("\(c.account) · \(c.folder)").lineLimit(1)
                }.font(.caption).foregroundStyle(.secondary)
            }
            Spacer(minLength: 6)
            if c.state == "waiting" { Pill(text: "needs you", color: .waiting) }
            else if let q = c.queue, !q.isEmpty { Pill(text: "\(q.count) queued", color: .accentC) }
            else if c.state == "working" { Pill(text: "working", color: .working) }
            else if let t = c.lastActive, t > 0 { Text(relative(Double(t))).font(.caption2).foregroundStyle(.tertiary) }
        }
    }
}

// MARK: Chats

struct ChatsView: View {
    @EnvironmentObject var store: Store
    @State private var q = ""
    @State private var filter = "All"
    var accounts: [String] { Array(Set(store.chats.map(\.account))).sorted() }
    var filtered: [ChatRow] {
        let s = q.lowercased()
        let rank = ["waiting": 0, "working": 1, "idle": 2]
        return store.chats
            .filter { s.isEmpty || ($0.title + " " + $0.folder + " " + $0.account).lowercased().contains(s) }
            .filter { c in
                switch filter {
                case "All": return true
                case "Live": return c.state != "idle"
                default: return c.account == filter
                }
            }
            .sorted { (rank[$0.state] ?? 3, -($0.lastActive ?? 0)) < (rank[$1.state] ?? 3, -($1.lastActive ?? 0)) }
    }
    var body: some View {
        NavigationStack {
            List {
                if store.error != nil { ConnectionBanner().listRowBackground(Color.clear).listRowSeparator(.hidden).listRowInsets(.init(top: 4, leading: 16, bottom: 4, trailing: 16)) }
                chips.listRowBackground(Color.clear).listRowSeparator(.hidden).listRowInsets(.init(top: 0, leading: 0, bottom: 4, trailing: 0))
                ForEach(filtered) { c in
                    NavigationLink(value: c) { ChatRowView(c: c).padding(.vertical, 2) }
                        .listRowBackground(Color.clear)
                        .swipeActions(edge: .trailing) {
                            if c.state == "working" {
                                Button(role: .destructive) { Task { await store.act("Stopped") { try await API.shared.stop(c.id) } } } label: { Label("Stop", systemImage: "stop.fill") }
                            }
                        }
                }
            }
            .listStyle(.plain)
            .scrollContentBackground(.hidden)
            .background(BackdropView())
            .animation(.snappy, value: filtered.map(\.id))
            .overlay { if store.state != nil && filtered.isEmpty { ContentUnavailableView(q.isEmpty ? "No chats" : "No matches", systemImage: "bubble.left.and.bubble.right") } }
            .searchable(text: $q, prompt: "Search chats")
            .refreshable { await store.refresh() }
            .navigationTitle("Chats")
            .navigationDestination(for: ChatRow.self) { ChatDetail(chatId: $0.id) }
            .sensoryFeedback(.selection, trigger: filter)
        }
    }
    var chips: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            GlassEffectContainer(spacing: 8) {
                HStack(spacing: 8) {
                    ForEach(["All", "Live"] + accounts, id: \.self) { f in
                        let on = filter == f
                        let col = store.chats.first { $0.account == f }.map { Color(hex: $0.color) }
                        Button { withAnimation(.snappy) { filter = f } } label: {
                            HStack(spacing: 5) {
                                if let col { Circle().fill(col).frame(width: 7, height: 7) }
                                Text(f).font(.footnote.weight(on ? .semibold : .regular))
                            }
                            .padding(.horizontal, 12).padding(.vertical, 7)
                            .glassEffect(on ? .regular.tint((col ?? .accentC).opacity(0.35)).interactive() : .regular.interactive(), in: Capsule())
                        }.buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, 16)
            }
        }
    }
}

struct ChatDetail: View {
    @EnvironmentObject var store: Store
    let chatId: String
    @State private var text = ""
    @State private var loaded = false
    @State private var rev: String?
    @State private var draft = ""
    @State private var sending = false
    @State private var sent = 0
    @FocusState private var focused: Bool
    @State private var showSummary = false
    var chat: ChatRow? { store.chats.first { $0.id == chatId } }

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                VStack(spacing: 10) {
                    if let a = store.approval(for: chatId) { ApprovalCard(a: a) }
                    if text.isEmpty {
                        VStack(spacing: 10) {
                            if loaded { Image(systemName: "text.bubble").font(.system(size: 34, weight: .light)).foregroundStyle(.secondary) } else { ProgressView() }
                            Text(loaded ? "No output yet" : "Loading output…").font(.headline)
                            if loaded { Text("Send a message and Corral starts this chat on your Mac.").font(.subheadline).foregroundStyle(.secondary).multilineTextAlignment(.center) }
                        }.frame(maxWidth: .infinity).padding(.top, 120).padding(.horizontal, 30)
                    } else {
                        Transcript(text: text)
                    }
                    Color.clear.frame(height: 1).id("end")
                }
                .padding(.horizontal, 12).padding(.top, 8)
            }
            .defaultScrollAnchor(.bottom)
            .onChange(of: text) { _, _ in withAnimation(.easeOut(duration: 0.2)) { proxy.scrollTo("end", anchor: .bottom) } }
            .scrollDismissesKeyboard(.interactively)
        }
        .safeAreaInset(edge: .bottom) { composer }
        .background(BackdropView())
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.hidden, for: .tabBar)
        .toolbar {
            ToolbarItem(placement: .principal) {
                VStack(spacing: 1) {
                    HStack(spacing: 6) {
                        if let c = chat { PixelLogo(key: Logo.key(agent: c.agent, provider: c.provider), size: 14, tint: Color(hex: c.color)) }
                        Text(chat?.title ?? "Chat").font(.subheadline.weight(.semibold)).lineLimit(1)
                    }
                    HStack(spacing: 5) { StateDot(state: chat?.state ?? "idle"); Text(label).font(.caption2).foregroundStyle(.secondary) }
                }
            }
            ToolbarItem(placement: .topBarTrailing) {
                Button { showSummary = true } label: { Image(systemName: "list.bullet.rectangle.portrait") }.accessibilityLabel("Summary")
            }
            if chat?.state == "working" {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(role: .destructive) { Task { await store.act("Stopped") { try await API.shared.stop(chatId) } } } label: { Image(systemName: "stop.fill") }
                        .tint(.red).accessibilityLabel("Stop")
                }
            }
        }
        .sensoryFeedback(.impact(weight: .light), trigger: sent)
        .sheet(isPresented: $showSummary) { SummarySheet(chatId: chatId, title: chat?.title ?? "Chat").presentationDetents([.medium, .large]).presentationDragIndicator(.visible) }
        .task(id: chatId) {
            while !Task.isCancelled {
                if let r = try? await API.shared.live(chatId, rev: rev) { if r.changed { text = r.text ?? ""; rev = r.rev }; withAnimation { loaded = true } }
                // Live output every 2 s while the agent works, 8 s when it's idle.
                try? await Task.sleep(for: .seconds(chat?.state == "idle" ? 8 : 2))
            }
        }
    }

    var label: String {
        switch chat?.state { case "working": "Working"; case "waiting": "Needs you"; default: chat?.running == true ? "Ready" : "Stopped" }
    }

    var composer: some View {
        VStack(spacing: 8) {
            if let q = chat?.queue, !q.isEmpty {
                Label("\(q.count) prompt\(q.count == 1 ? "" : "s") queued for after this turn", systemImage: "text.badge.plus")
                    .font(.caption).foregroundStyle(.secondary).frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 6)
            }
            if let a = store.activity.first(where: { $0.chatId == chatId }), !a.changed.isEmpty {
                ActivityStrip(a: a, expanded: true).glassEffect(.regular, in: RoundedRectangle(cornerRadius: 16))
            }
            if draft.isEmpty && !focused {
                ScrollView(.horizontal, showsIndicators: false) {
                    GlassEffectContainer(spacing: 6) {
                        HStack(spacing: 6) {
                            ForEach(["Continue", "Run the tests", "Commit this", "What changed?", "Stop and summarise"], id: \.self) { q in
                                Button(q) { draft = q; focused = true }
                                    .font(.caption.weight(.medium)).padding(.horizontal, 12).padding(.vertical, 7)
                                    .foregroundStyle(.primary)
                                    .glassEffect(.regular.interactive(), in: Capsule())
                            }
                        }
                    }
                }
                .scrollClipDisabled()
                .transition(.move(edge: .bottom).combined(with: .opacity))
            }
            GlassEffectContainer(spacing: 8) {
                HStack(alignment: .bottom, spacing: 8) {
                    TextField(chat?.state == "working" ? "Queue a follow-up…" : "Message \(chat?.title ?? "agent")…", text: $draft, axis: .vertical)
                        .lineLimit(1...6).focused($focused)
                        .padding(.horizontal, 16).padding(.vertical, 11)
                        .glassEffect(.regular.interactive(), in: RoundedRectangle(cornerRadius: 22))
                    let empty = draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                    Button { send(queue: chat?.state == "working") } label: {
                        Image(systemName: chat?.state == "working" ? "text.badge.plus" : "arrow.up")
                            .font(.body.bold()).frame(width: 42, height: 42)
                            .foregroundStyle(empty ? Color.secondary : Color.black)
                            .glassEffect(empty ? .regular : .regular.tint(Color.accentC).interactive(), in: Circle())
                    }
                    .disabled(empty || sending)
                    .accessibilityLabel(chat?.state == "working" ? "Queue" : "Send")
                    .contextMenu {
                        Button("Send now") { send(queue: false) }
                        Button("Queue for after this turn") { send(queue: true) }
                    }
                }
            }
        }
        .padding(.horizontal, 12).padding(.bottom, 8).padding(.top, 4)
        .animation(.snappy, value: draft.isEmpty && !focused)
    }

    func send(queue: Bool) {
        let t = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !t.isEmpty else { return }
        sending = true
        Task {
            let ok = await store.act(queue ? "Queued" : "Sent") { try await API.shared.prompt(chatId, t, queue: queue) }
            if ok { draft = ""; sent += 1 }
            sending = false
        }
    }
}

// MARK: Tasks

struct TasksView: View {
    @EnvironmentObject var store: Store
    @State private var adding = false
    @State private var agents: API.AgentsPayload?
    func loadAgents() async { agents = try? await API.shared.agents() }
    var todo: [TaskRow] { store.tasks.filter { $0.status != "running" } }
    var running: [TaskRow] { store.tasks.filter { $0.status == "running" } }
    var body: some View {
        NavigationStack {
            List {
                if store.error != nil { ConnectionBanner().listRowBackground(Color.clear).listRowSeparator(.hidden) }
                if let a = agents, !a.agents.isEmpty {
                    Section("Saved agents") {
                        ForEach(a.agents) { ag in
                            HStack(spacing: 12) {
                                PixelLogo(key: Logo.key(agent: ag.agent, provider: nil), size: 16)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(ag.name).font(.subheadline)
                                    Text([ag.model, ag.schedule.map { _ in "scheduled" }, ag.folder.map { ($0 as NSString).lastPathComponent }].compactMap { $0 }.joined(separator: " · "))
                                        .font(.caption).foregroundStyle(.secondary)
                                }
                                Spacer()
                                if ag.folder != nil {
                                    Button { Task { await store.act("Started \(ag.name)") { try await API.shared.runAgent(ag.id) }; await loadAgents() } } label: { Image(systemName: "play.fill") }
                                        .buttonStyle(.glass).controlSize(.small).accessibilityLabel("Run \(ag.name)")
                                }
                            }
                            .listRowBackground(Color.card.opacity(0.6))
                        }
                    }
                }
                if let runs = agents?.runs.prefix(6), !runs.isEmpty {
                    Section("Agent results") {
                        ForEach(Array(runs)) { r in
                            HStack {
                                Circle().fill(r.running ? Color.working : (r.outcome?.hasPrefix("skipped") ?? false) ? Color.secondary : Color.accentC).frame(width: 7, height: 7)
                                Text(r.name).font(.subheadline)
                                Spacer()
                                Text(r.running ? "working…" : r.outcome ?? r.changes ?? "no changes").font(.caption).foregroundStyle(.secondary).lineLimit(1)
                            }
                            .listRowBackground(Color.card.opacity(0.6))
                        }
                    }
                }
                if !running.isEmpty {
                    Section("Running") { ForEach(running) { TaskLine(t: $0) } }
                }
                if !todo.isEmpty { Section {
                    ForEach(todo) { TaskLine(t: $0) }
                } header: {
                    HStack { Text("To do"); Spacer(); if todo.count > 1 { Button("Start all") { Task { await store.act("Starting \(todo.count) tasks") { try await API.shared.startTask(nil) } } }.font(.caption.bold()).textCase(nil) } }
                } }
            }
            .listStyle(.insetGrouped)
            .scrollContentBackground(.hidden)
            .background(BackdropView())
            .animation(.snappy, value: store.tasks.map(\.id))
            .overlay { if store.state != nil && store.tasks.isEmpty && (agents?.agents.isEmpty ?? true) { ContentUnavailableView { Label("No tasks", systemImage: "checklist") } description: { Text("Add a task and an agent will pick it up on your Mac.") } actions: { Button("Add a task") { adding = true }.buttonStyle(.glassProminent) } } }
            .navigationTitle("Tasks")
            .toolbar { Button { adding = true } label: { Image(systemName: "plus") }.accessibilityLabel("Add task") }
            .sheet(isPresented: $adding) { AddTask().presentationDetents([.medium, .large]) }
            .refreshable { await store.refresh(); await loadAgents() }
            .task { await loadAgents() }
        }
    }
}

struct TaskLine: View {
    @EnvironmentObject var store: Store
    let t: TaskRow
    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: t.status == "running" ? "circle.dotted.circle.fill" : "circle").font(.title3)
                .foregroundStyle(t.status == "running" ? Color.working : .secondary)
                .symbolEffect(.rotate, isActive: t.status == "running")
            VStack(alignment: .leading, spacing: 3) {
                Text(t.title).font(.subheadline).lineLimit(2)
                HStack(spacing: 6) {
                    PixelLogo(key: Logo.key(agent: t.agent, provider: nil), size: 12)
                    Text(t.agent == "codex" ? "Codex" : "Claude Code").font(.caption).foregroundStyle(.secondary)
                    if let n = t.note, !n.isEmpty { Text("· \(n)").font(.caption).foregroundStyle(.tertiary).lineLimit(1) }
                }
            }
            Spacer()
            if t.status != "running" {
                Button { Task { await store.act("Started") { try await API.shared.startTask(t.id) } } } label: { Image(systemName: "play.fill") }
                    .buttonStyle(.glass).controlSize(.small).accessibilityLabel("Start")
            }
        }
        .listRowBackground(Color.card.opacity(0.6))
        .swipeActions(edge: .trailing) {
            if t.status == "running" {
                Button("Done") { Task { await store.act("Marked done") { try await API.shared.doneTask(t.id, merge: false) } } }.tint(.accentC)
                Button("Merge") { Task { await store.act("Merged and done") { try await API.shared.doneTask(t.id, merge: true) } } }.tint(.working)
            }
        }
    }
}

struct AddTask: View {
    @EnvironmentObject var store: Store
    @Environment(\.dismiss) var dismiss
    @State private var title = ""
    @State private var prompt = ""
    @State private var folder = ""
    @State private var agent = "claude"
    @State private var startNow = true
    @State private var folders: [String] = []
    @State private var busy = false
    @State private var loadError: String?
    var body: some View {
        NavigationStack {
            Form {
                Section("What should it do?") {
                    TextField("Title (optional)", text: $title)
                    TextField("Describe the task", text: $prompt, axis: .vertical).lineLimit(3...8)
                }
                Section("Where") {
                    if let e = loadError { Text(e).font(.footnote).foregroundStyle(.orange) }
                    else if folders.isEmpty { Text("Loading your project folders…").foregroundStyle(.secondary) }
                    Picker("Project", selection: $folder) {
                        ForEach(folders, id: \.self) { f in Text(URL(fileURLWithPath: f).lastPathComponent).tag(f) }
                    }
                    Picker("Agent", selection: $agent) { Text("Claude Code").tag("claude"); Text("Codex").tag("codex") }.pickerStyle(.segmented)
                }
                Section { Toggle("Start now", isOn: $startNow) } footer: { Text("Corral starts it in its own worktree on the account with the most room left.") }
            }
            .navigationTitle("New task").navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel", systemImage: "xmark") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Add", systemImage: "checkmark") {
                        busy = true
                        Task {
                            let ok = await store.act(startNow ? "Task started" : "Task added") { try await API.shared.addTask(title: title, prompt: prompt, folder: folder, agent: agent, start: startNow) }
                            busy = false
                            if ok { dismiss() }
                        }
                    }.disabled(prompt.trimmingCharacters(in: .whitespaces).isEmpty || folder.isEmpty || busy)
                }
            }
            .task {
                do {
                    folders = try await API.shared.folders()
                    if folders.isEmpty { loadError = "No project folders yet. Start a chat in a folder on your Mac first." }
                } catch {
                    loadError = (error as? APIError)?.message == "Not found." ? "Update Corral on your Mac to add tasks from your phone." : error.localizedDescription
                }
                if folder.isEmpty { folder = folders.first ?? "" }
            }
        }
    }
}

// MARK: Usage & settings

struct AccountView: View {
    @EnvironmentObject var store: Store
    @State private var confirmUnpair = false
    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    ConnectionBanner()
                    let usage = store.state?.usage ?? []
                    if usage.isEmpty {
                        Label("Usage shows up after an account runs a chat.", systemImage: "gauge.with.dots.needle.0percent")
                            .font(.subheadline).foregroundStyle(.secondary)
                            .frame(maxWidth: .infinity, alignment: .leading).padding(14)
                            .glassEffect(.regular, in: RoundedRectangle(cornerRadius: 22))
                    } else {
                        LazyVGrid(columns: [GridItem(.flexible(), spacing: 10), GridItem(.flexible(), spacing: 10)], spacing: 10) {
                            ForEach(usage) { u in usageCard(u) }
                        }
                    }
                    let paused = store.chats.filter { ($0.pausedUntil ?? 0) > 0 }
                    if !paused.isEmpty {
                        SectionHeader(title: "Paused at a limit", count: paused.count)
                        VStack(alignment: .leading, spacing: 8) {
                            ForEach(paused) { c in ChatRowView(c: c) }
                            Button("Continue all now") { Task { await store.act("Continuing paused chats") { try await API.shared.continueAll() } } }
                                .buttonStyle(.glassProminent).frame(maxWidth: .infinity)
                        }
                        .padding(12).glassEffect(.regular, in: RoundedRectangle(cornerRadius: 22))
                    }
                    SectionHeader(title: "Look")
                    LookPicker()
                    SectionHeader(title: "Connection")
                    VStack(spacing: 0) {
                        row("Mac", API.shared.base?.host() ?? "—", icon: "laptopcomputer")
                        Divider().padding(.leading, 44)
                        row("Last update", store.lastSync.map { $0.formatted(date: .omitted, time: .standard) } ?? "—", icon: "arrow.triangle.2.circlepath")
                        Divider().padding(.leading, 44)
                        Button(role: .destructive) { confirmUnpair = true } label: {
                            Label("Unpair this phone", systemImage: "iphone.slash").frame(maxWidth: .infinity, alignment: .leading).padding(14)
                        }.foregroundStyle(.red)
                    }
                    .glassEffect(.regular, in: RoundedRectangle(cornerRadius: 22))
                }
                .padding(.horizontal, 16).padding(.bottom, 24)
            }
            .background(BackdropView())
            .navigationTitle("Usage")
            .refreshable { await store.refresh() }
            .confirmationDialog("Unpair this phone?", isPresented: $confirmUnpair, titleVisibility: .visible) {
                Button("Unpair", role: .destructive) { Task { await store.unpair() } }
            } message: { Text("You'll need a new pairing link from Corral on your Mac.") }
        }
    }
    func usageCard(_ u: Usage) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 6) {
                Circle().fill(Color(hex: u.color)).frame(width: 8, height: 8)
                Text(u.account).font(.subheadline.weight(.semibold)).lineLimit(1)
            }
            HStack(spacing: 14) {
                gauge("5h", u.session, Color(hex: u.color))
                gauge("Week", u.weekly, Color(hex: u.color))
            }
            if let r = u.session?.resetsAt, r > 0 { Text("resets \(relative(r))").font(.caption2).foregroundStyle(.tertiary) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(14)
        .glassEffect(.regular.tint(Color(hex: u.color).opacity(0.10)), in: RoundedRectangle(cornerRadius: 22))
    }
    func gauge(_ label: String, _ w: Win?, _ c: Color) -> some View {
        VStack(spacing: 4) {
            ZStack {
                Ring(value: (w?.used ?? 0) / 100, color: c, size: 50, line: 6)
                Text("\(Int(w?.used ?? 0))").font(.caption.weight(.bold).monospacedDigit()).contentTransition(.numericText())
            }
            Text(label).font(.caption2).foregroundStyle(.secondary)
        }
    }
    func row(_ k: String, _ v: String, icon: String) -> some View {
        HStack(spacing: 12) {
            Image(systemName: icon).foregroundStyle(.secondary).frame(width: 20)
            Text(k)
            Spacer()
            Text(v).foregroundStyle(.secondary).monospacedDigit()
        }.padding(14)
    }
}

/// What an agent is doing right now on the Mac: project, current step, changed files.
struct ActivityStrip: View {
    let a: API.Activity
    var expanded = false
    var plain = false
    @State private var open = false
    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                Label((a.project as NSString).lastPathComponent, systemImage: "folder.fill").font(.caption.weight(.medium)).foregroundStyle(.secondary)
                if !a.changed.isEmpty {
                    Text("\(a.changed.count) file\(a.changed.count == 1 ? "" : "s")").font(.caption).foregroundStyle(.secondary)
                    Text("+\(a.changed.reduce(0) { $0 + $1.added })").font(.caption.monospacedDigit()).foregroundStyle(.green)
                    Text("−\(a.changed.reduce(0) { $0 + $1.deleted })").font(.caption.monospacedDigit()).foregroundStyle(.red)
                }
                Spacer()
                if expanded && !a.changed.isEmpty {
                    Button { withAnimation(.snappy) { open.toggle() } } label: {
                        Image(systemName: "chevron.down").rotationEffect(.degrees(open ? 180 : 0))
                    }.font(.caption).buttonStyle(.plain).foregroundStyle(.secondary)
                }
            }
            if !a.action.isEmpty {
                HStack(spacing: 6) {
                    Image(systemName: "sparkle").font(.caption2).foregroundStyle(Color.working).symbolEffect(.pulse)
                    Text("\(a.tool) · \(a.file.map { ($0 as NSString).lastPathComponent } ?? a.action)")
                        .font(.caption.monospaced()).foregroundStyle(.secondary).lineLimit(1)
                }
            }
            if open {
                ForEach(a.changed.prefix(30), id: \.self) { f in
                    HStack(spacing: 6) {
                        Text(f.status == "??" ? "new" : f.status).font(.caption2.bold()).foregroundStyle(f.status == "M" ? .orange : f.status == "D" ? .red : .green).frame(width: 30, alignment: .leading)
                        Text(f.path).font(.caption.monospaced()).lineLimit(1).truncationMode(.head)
                        Spacer()
                        Text("+\(f.added) −\(f.deleted)").font(.caption2.monospacedDigit()).foregroundStyle(.secondary)
                    }
                    .transition(.opacity.combined(with: .move(edge: .top)))
                }
            }
        }
        .padding(.horizontal, plain ? 0 : 12).padding(.vertical, plain ? 0 : 9)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(plain ? Color.clear : Color.inset, in: RoundedRectangle(cornerRadius: 14))
    }
}


/// Pick a style; the same seven as Customize on the Mac.
struct LookPicker: View {
    @AppStorage("look") private var look = Look.corral.rawValue
    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 10) {
                ForEach(Look.allCases) { l in
                    Button {
                        withAnimation(.smooth) { look = l.rawValue }
                        UIImpactFeedbackGenerator(style: .light).impactOccurred()
                    } label: {
                        VStack(alignment: .leading, spacing: 6) {
                            ZStack(alignment: .topLeading) {
                                RoundedRectangle(cornerRadius: min(l.radius, 10)).fill(Color(hex: l.bg))
                                VStack(alignment: .leading, spacing: 4) {
                                    RoundedRectangle(cornerRadius: 3).fill(Color(hex: l.card)).frame(width: 46, height: 10)
                                    RoundedRectangle(cornerRadius: 3).fill(Color(hex: l.accent)).frame(width: 30, height: 10)
                                    RoundedRectangle(cornerRadius: 3).fill(Color(hex: l.card)).frame(width: 52, height: 10)
                                }.padding(8)
                            }
                            .frame(width: 84, height: 58)
                            .overlay(RoundedRectangle(cornerRadius: min(l.radius, 10)).stroke(look == l.rawValue ? Color.accentC : Color.line, lineWidth: look == l.rawValue ? 2 : 1))
                            Text(l.name).font(.caption.weight(.medium)).fontDesign(l.design).foregroundStyle(look == l.rawValue ? .primary : .secondary)
                        }
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(l.name)
                    .accessibilityAddTraits(look == l.rawValue ? .isSelected : [])
                }
            }.padding(12)
        }
        .glassEffect(.regular, in: RoundedRectangle(cornerRadius: 22))
    }
}


/// A chat's output as messages: "You:" lines as your bubbles, the agent's replies as plain readable text.
struct Transcript: View {
    let text: String
    struct Msg: Identifiable { let id: Int; let mine: Bool; let body: String }
    var msgs: [Msg] {
        var out: [Msg] = []
        for (i, block) in text.components(separatedBy: "\n\n").enumerated() {
            let b = block.components(separatedBy: "\n")
                .filter { l in let t = l.trimmingCharacters(in: .whitespaces); return !(t.hasPrefix("[") && t.hasSuffix("]") && !t.contains(" ")) && !t.allSatisfy({ "─━│┃┌┐└┘├┤┬┴┼╭╮╯╰ ".contains($0) }) || t.isEmpty }
                .joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
            if b.isEmpty || b == "Claude:" || b == "AI:" { continue }
            if b.hasPrefix("You: ") { out.append(.init(id: i, mine: true, body: String(b.dropFirst(5)))); continue }
            var body = b
            for p in ["Claude: ", "AI: "] where body.hasPrefix(p) { body = String(body.dropFirst(p.count)) }
            // Join with the previous reply so one answer reads as one block.
            if let last = out.last, !last.mine { out[out.count - 1] = .init(id: last.id, mine: false, body: last.body + "\n\n" + body) }
            else { out.append(.init(id: i, mine: false, body: body)) }
        }
        return out
    }
    var body: some View {
        LazyVStack(alignment: .leading, spacing: 14) {
            ForEach(msgs) { m in
                if m.mine {
                    Text(m.body).font(.body)
                        .padding(.horizontal, 14).padding(.vertical, 10)
                        .background(Color.accentC.opacity(0.22), in: RoundedRectangle(cornerRadius: 18, style: .continuous))
                        .frame(maxWidth: .infinity, alignment: .trailing).padding(.leading, 48)
                        .textSelection(.enabled)
                } else {
                    Text(LocalizedStringKey(m.body.replacingOccurrences(of: "[", with: "[\u{200B}")))
                        .font(.callout).lineSpacing(4)
                        .foregroundStyle(.primary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 6)
                        .textSelection(.enabled)
                }
            }
        }
    }
}


/// A short read of one chat: what it's doing, its plan, what changed, its last reply, and any question to answer.
struct SummarySheet: View {
    @EnvironmentObject var store: Store
    @Environment(\.dismiss) var dismiss
    let chatId: String; let title: String
    @State private var s: API.Summary?
    @State private var picked: Set<Int> = []
    @State private var openFile: String?
    @State private var busy = false

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    if let s {
                        if let q = s.question { question(q) }
                        if let a = store.approval(for: chatId) { ApprovalCard(a: a) }
                        section("Now") {
                            Text(s.doing ?? (s.state == "idle" ? "Idle, waiting for your next message." : "Working…")).font(.body)
                        }
                        if !s.todos.isEmpty {
                            let done = s.todos.filter { $0.status == "completed" }.count
                            section("Plan · \(done) of \(s.todos.count)") {
                                ForEach(s.todos, id: \.self) { t in
                                    Label(t.content, systemImage: t.status == "completed" ? "checkmark.circle.fill" : t.status == "in_progress" ? "circle.dotted" : "circle")
                                        .font(.callout).foregroundStyle(t.status == "completed" ? .secondary : .primary)
                                        .symbolRenderingMode(.hierarchical)
                                }
                            }
                        }
                        if !s.files.isEmpty {
                            section("Changed · \(s.files.count) file\(s.files.count == 1 ? "" : "s") · +\(s.files.map(\.added).reduce(0, +)) −\(s.files.map(\.deleted).reduce(0, +))") {
                                ForEach(s.files, id: \.self) { f in
                                    Button { withAnimation(.snappy) { openFile = openFile == f.path ? nil : f.path } } label: {
                                        HStack {
                                            Text((f.path as NSString).lastPathComponent).font(.callout.weight(.medium)).lineLimit(1)
                                            Text((f.path as NSString).deletingLastPathComponent).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                                            Spacer()
                                            Text("+\(f.added)").foregroundStyle(Color.working).font(.caption.monospacedDigit())
                                            Text("−\(f.deleted)").foregroundStyle(.red).font(.caption.monospacedDigit())
                                        }
                                    }.buttonStyle(.plain)
                                    if openFile == f.path { diff(for: f.path, in: s.diff) }
                                }
                            }
                        }
                        if let r = s.reply, !r.isEmpty {
                            section("Last reply") { Text(LocalizedStringKey(r)).font(.callout).lineSpacing(3).textSelection(.enabled) }
                        }
                    } else {
                        ProgressView().frame(maxWidth: .infinity).padding(.top, 60)
                    }
                }
                .padding(16)
            }
            .navigationTitle(title).navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
            .refreshable { await load() }
        }
        .task {
            while !Task.isCancelled { await load(); try? await Task.sleep(for: .seconds(4)) }
        }
    }

    func load() async { if let x = try? await API.shared.summary(chatId) { withAnimation(.snappy) { s = x } } }

    @ViewBuilder func section<C: View>(_ title: String, @ViewBuilder _ c: () -> C) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title.uppercased()).font(.caption2.weight(.semibold)).foregroundStyle(.secondary)
            VStack(alignment: .leading, spacing: 8) { c() }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(14)
                .glassEffect(.regular, in: RoundedRectangle(cornerRadius: 18))
        }
    }

    /// The diff lines of one file, coloured, capped so a big file doesn't flood the sheet.
    func diff(for path: String, in all: String) -> some View {
        let parts = all.components(separatedBy: "diff --git ")
        let mine = parts.first { $0.contains(" b/\(path)") } ?? ""
        let lines = mine.components(separatedBy: "\n").filter { ($0.hasPrefix("+") || $0.hasPrefix("-")) && !$0.hasPrefix("+++") && !$0.hasPrefix("---") }.prefix(60)
        return VStack(alignment: .leading, spacing: 1) {
            if lines.isEmpty { Text("No preview for this file.").font(.caption).foregroundStyle(.secondary) }
            ForEach(Array(lines.enumerated()), id: \.offset) { _, l in
                Text(l).font(.system(size: 11, design: .monospaced)).lineLimit(2)
                    .foregroundStyle(l.hasPrefix("+") ? Color.working : Color.red)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .padding(8).background(Color.inset, in: RoundedRectangle(cornerRadius: 10))
    }

    /// Claude asked something: tap one answer, or several when it allows more than one.
    func question(_ q: API.Summary.Question) -> some View {
        let multi = q.multiSelect == true
        return section(q.header ?? "Claude is asking") {
            Text(q.question).font(.body.weight(.semibold))
            if multi { Text("Pick any that apply").font(.caption).foregroundStyle(.secondary) }
            ForEach(Array(q.options.enumerated()), id: \.offset) { i, o in
                Button {
                    if multi { if picked.contains(i) { picked.remove(i) } else { picked.insert(i) } }
                    else { send(["\(i + 1)"]) }
                } label: {
                    HStack(alignment: .top, spacing: 10) {
                        Image(systemName: multi ? (picked.contains(i) ? "checkmark.square.fill" : "square") : "\(i + 1).circle.fill")
                            .foregroundStyle(Color.accentC).font(.title3)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(o.label).font(.callout.weight(.medium))
                            if let d = o.description, !d.isEmpty { Text(d).font(.caption).foregroundStyle(.secondary) }
                        }
                        Spacer(minLength: 0)
                    }
                    .padding(10).frame(maxWidth: .infinity, alignment: .leading)
                    .background(picked.contains(i) ? Color.accentC.opacity(0.15) : Color.inset, in: RoundedRectangle(cornerRadius: 12))
                }.buttonStyle(.plain).disabled(busy)
            }
            if multi {
                Button { send(picked.sorted().map { "\($0 + 1)" } + ["right", "enter"]) } label: {
                    Text(picked.isEmpty ? "Pick at least one" : "Send \(picked.count) answer\(picked.count == 1 ? "" : "s")").frame(maxWidth: .infinity)
                }
                .buttonStyle(.glassProminent).disabled(picked.isEmpty || busy)
            }
        }
    }

    func send(_ keys: [String]) {
        busy = true
        Task {
            if await store.act("Answered", { try await API.shared.answer(chatId, keys: keys) }) { picked = [] }
            try? await Task.sleep(for: .seconds(1)); await load(); busy = false
        }
    }
}
