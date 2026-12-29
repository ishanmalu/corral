import SwiftUI
import VisionKit
import AVFoundation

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
            .inked()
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

extension View {
    /// This look's own text colours, also behind `.secondary` and `.tertiary`.
    func inked() -> some View {
        let i = Look.current.ink
        return foregroundStyle(i.0, i.1, i.2)
    }
    /// What content sits on. Solid and quiet, so glass stays for what you press; the two glass looks keep glass.
    @ViewBuilder func card(_ r: CGFloat = 20, tint: Color? = nil) -> some View {
        let look = Look.current
        let shape = RoundedRectangle(cornerRadius: look.radius == 22 ? r : look.radius, style: .continuous)
        if look == .glass || look == .glassLight {
            glassEffect(tint.map { .regular.tint($0.opacity(0.14)) } ?? .regular, in: shape)
        } else {
            background(tint.map { AnyShapeStyle($0.opacity(0.10)) } ?? AnyShapeStyle(.clear), in: shape)
                .background(Color.card, in: shape)
                .overlay(shape.strokeBorder(tint?.opacity(0.35) ?? Color.line, lineWidth: look == .win95 || look == .nokia ? 1.5 : 1))
                .shadow(color: .black.opacity(look.light ? 0 : 0.28), radius: 10, y: 4)
        }
    }
    /// At least 44 points to tap, however small it looks.
    func tappable() -> some View { frame(minWidth: 44, minHeight: 44).contentShape(Rectangle()) }
}

/// A card gives a little under the finger.
struct PressStyle: ButtonStyle {
    @Environment(\.accessibilityReduceMotion) private var still
    func makeBody(configuration c: Configuration) -> some View {
        c.label.scaleEffect(c.isPressed && !still ? 0.975 : 1).opacity(c.isPressed ? 0.85 : 1)
            .animation(.snappy(duration: 0.18), value: c.isPressed)
    }
}
extension ButtonStyle where Self == PressStyle { static var press: PressStyle { PressStyle() } }

/// Something didn't load: what went wrong, and another try.
struct LoadError: View {
    let text: String; let retry: () -> Void
    var body: some View {
        VStack(spacing: 12) {
            Image(systemName: "wifi.exclamationmark").font(.system(size: 30, weight: .light)).foregroundStyle(Color.warn)
            Text(text).font(.subheadline).multilineTextAlignment(.center)
            Button("Try again", action: retry).buttonStyle(.glass)
        }.frame(maxWidth: .infinity).padding(.horizontal, 30)
    }
}

struct ToastView: View {
    @EnvironmentObject var store: Store
    var body: some View {
        if let t = store.toast {
            HStack(spacing: 10) {
                Text(t).font(.subheadline.weight(.medium)).multilineTextAlignment(store.toastStays ? .leading : .center)
                if store.toastStays {
                    Button { withAnimation(.snappy) { store.toast = nil } } label: { Image(systemName: "xmark").font(.footnote.bold()).tappable() }
                        .buttonStyle(.plain).accessibilityLabel("Dismiss")
                }
            }
                .inked()
                .padding(.leading, 16).padding(.trailing, store.toastStays ? 4 : 16).padding(.vertical, store.toastStays ? 2 : 10)
                .glassEffect(.regular, in: RoundedRectangle(cornerRadius: 22))
                .overlay(RoundedRectangle(cornerRadius: 22).stroke(Color.line))
                .padding(.top, 8).padding(.horizontal, 16)
                .transition(.move(edge: .top).combined(with: .opacity))
        }
    }
}

struct StateDot: View {
    let state: String
    @State private var pulse = false
    @Environment(\.accessibilityReduceMotion) private var still
    var color: Color { state == "working" ? .working : state == "waiting" ? .waiting : .secondary.opacity(0.5) }
    var body: some View {
        Circle().fill(color).frame(width: 8, height: 8)
            .overlay(Circle().stroke(color.opacity(0.5), lineWidth: 6).scaleEffect(pulse ? 1.6 : 0.6).opacity(pulse ? 0 : 0.8).opacity(state == "idle" ? 0 : 1))
            // Only live chats pulse: an endless animation per idle row costs battery for nothing.
            .onAppear { if state != "idle" && !still { withAnimation(.easeOut(duration: 1.4).repeatForever(autoreverses: false)) { pulse = true } } }
            .onChange(of: state) { _, s in
                if s == "idle" || still { withAnimation(.default) { pulse = false } }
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

// MARK: - Pairing

struct PairView: View {
    @EnvironmentObject var store: Store
    @State private var link = ""
    @State private var busy = false
    @State private var scanning = false
    @State private var noCamera = false
    @Environment(\.openURL) private var openURL

    /// Asks for the camera first; a refused camera would only show a black page.
    func scan() async {
        guard await AVCaptureDevice.requestAccess(for: .video), DataScannerViewController.isAvailable else { noCamera = true; return }
        scanning = true
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 22) {
                VStack(alignment: .leading, spacing: 10) {
                    Image(systemName: "circle.dotted.circle").font(.system(size: 44, weight: .light)).foregroundStyle(Color.accentC)
                    Text("Corral").font(.largeTitle.bold())
                    Text("Your coding agents, in your pocket. Approve requests, send prompts, run tasks and watch progress on your Mac.")
                        .foregroundStyle(Color.ink2)
                }.padding(.top, 40)

                VStack(alignment: .leading, spacing: 14) {
                    step(1, "On your Mac, open Corral › Settings › Phone and turn it on.")
                    step(2, "Install Tailscale on your Mac and this phone, then pick your Mac's Tailscale address. It's private and works from anywhere.")
                    step(3, "Scan the QR code, or copy the link and paste it here.")
                }
                .padding(16).background(Color.card, in: RoundedRectangle(cornerRadius: 16)).overlay(RoundedRectangle(cornerRadius: 16).stroke(Color.line))

                if DataScannerViewController.isSupported {
                    Button { Task { await scan() } } label: {
                        Label("Scan QR code", systemImage: "qrcode.viewfinder").frame(maxWidth: .infinity).padding(.vertical, 6).foregroundStyle(Color.onAccent)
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
                            if busy { ProgressView() } else { Text("Connect").bold().foregroundStyle(link.isEmpty ? Color.ink2 : Color.onAccent) }
                        }
                        .buttonStyle(.borderedProminent).disabled(link.isEmpty || busy)
                    }
                }

                if let e = store.error {
                    Label(e, systemImage: "exclamationmark.triangle.fill").font(.footnote).foregroundStyle(Color.warn)
                }
                Text("Corral shows new requests while it's open; it can't alert you once it's closed.")
                    .font(.footnote).foregroundStyle(Color.ink3)
                Text("Nothing goes through a server: your phone talks straight to your Mac. The link works once, then your phone gets its own key you can revoke from the Mac.")
                    .font(.footnote).foregroundStyle(Color.ink3)
            }
            .padding(24)
        }
        .scrollDismissesKeyboard(.interactively)
        .background(Color.bg.ignoresSafeArea())
        .alert("Corral can't use the camera", isPresented: $noCamera) {
            Button("Open Settings") { if let u = URL(string: UIApplication.openSettingsURLString) { openURL(u) } }
            Button("Cancel", role: .cancel) {}
        } message: { Text("Turn on Camera for Corral in Settings, or copy the link on your Mac and paste it here.") }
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
            Tab("Settings", systemImage: "gearshape.fill", value: 4) { AccountView() }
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
                LinearGradient(colors: [Color.accentC.opacity(0.09), .clear], startPoint: .top, endPoint: .init(x: 0.5, y: 0.45))
            }
        }.ignoresSafeArea()
    }
}

struct SectionHeader: View {
    let title: String; var count: Int? = nil; var trailing: AnyView? = nil
    var body: some View {
        HStack(spacing: 6) {
            Text(title).font(.subheadline.weight(.semibold)).foregroundStyle(Color.ink2)
            if let count { Text("\(count)").font(.caption.weight(.bold)).foregroundStyle(Color.ink3).contentTransition(.numericText()) }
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
                    Image(systemName: "wifi.exclamationmark").foregroundStyle(Color.warn)
                    Text(head).font(.footnote.weight(.medium)).lineLimit(2)
                    Spacer(minLength: 4)
                    Button { retrying = true; Task { await store.refresh(); retrying = false } } label: {
                        if retrying { ProgressView().controlSize(.small) } else { Text("Retry").font(.footnote.bold()) }
                    }.buttonStyle(.glass).controlSize(.small)
                }
                if open { Text(e).font(.caption).foregroundStyle(Color.ink2).textSelection(.enabled) }
            }
            .padding(12)
            .card(18, tint: .warn)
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
    @State private var goTo: String?
    var body: some View {
        NavigationStack {
            ScrollViewReader { page in
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    ConnectionBanner()
                    if store.state == nil && store.error == nil {
                        HStack(spacing: 10) { ProgressView(); Text("Connecting to your Mac…").foregroundStyle(Color.ink2) }
                            .frame(maxWidth: .infinity).padding(.vertical, 30)
                    }
                    if !store.approvals.isEmpty {
                        SectionHeader(title: "Needs you", count: store.approvals.count).id("needs")
                        ForEach(store.approvals) { ApprovalCard(a: $0).transition(.asymmetric(insertion: .scale(scale: 0.95).combined(with: .opacity), removal: .move(edge: .trailing).combined(with: .opacity))) }
                    }
                    if store.state != nil {
                        stats
                    }
                    if !store.working.isEmpty {
                        SectionHeader(title: "Working", count: store.working.count).id("working")
                        ForEach(store.working) { c in
                            NavigationLink(value: c) {
                                VStack(spacing: 8) {
                                    ChatRowView(c: c)
                                    if let a = store.activity.first(where: { $0.chatId == c.id }) { ActivityStrip(a: a) }
                                }
                                .padding(12)
                                .card()
                            }.buttonStyle(.press)
                        }
                    }
                    if store.state != nil, store.approvals.isEmpty, store.working.isEmpty {
                        HStack(spacing: 12) {
                            Image(systemName: "checkmark.seal.fill").font(.title2).foregroundStyle(Color.working)
                            VStack(alignment: .leading, spacing: 2) {
                                Text("All quiet").font(.subheadline.weight(.semibold))
                                Text(store.chats.isEmpty ? "Start a chat on your Mac or add a task." : "No agent is working or waiting on you.")
                                    .font(.caption).foregroundStyle(Color.ink2)
                            }
                            Spacer()
                            Button { tab = 3 } label: { Image(systemName: "plus") }.buttonStyle(.glass).accessibilityLabel("Add a task")
                        }
                        .padding(14)
                        .card()
                    }
                    if store.state != nil { usageStrip }
                    let left = store.tasks.filter { $0.status != "running" }
                    if !left.isEmpty {
                        SectionHeader(title: "Left to do", count: left.count, trailing: AnyView(Button("All") { tab = 3 }.font(.subheadline.weight(.semibold)).foregroundStyle(Color.accentC)))
                        Button { tab = 3 } label: {
                            VStack(alignment: .leading, spacing: 10) {
                                ForEach(left.prefix(3)) { t in
                                    HStack(spacing: 10) {
                                        Image(systemName: t.yours == true ? "person.circle" : "circle").foregroundStyle(Color.ink2)
                                        Text(t.title).font(.subheadline).lineLimit(1)
                                        Spacer(minLength: 6)
                                        if let f = t.fromTitle { Text(f).font(.caption).foregroundStyle(Color.ink2).lineLimit(1) }
                                    }
                                }
                            }
                            .padding(14).frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
                            .card()
                        }.buttonStyle(.press)
                    }
                    if store.state != nil { discover }
                    let recent = Array(store.chats.filter { $0.state == "idle" }.sorted { ($0.lastActive ?? 0) > ($1.lastActive ?? 0) }.prefix(6))
                    if !recent.isEmpty {
                        SectionHeader(title: "Recent", trailing: AnyView(Button("All") { tab = 1 }.font(.subheadline.weight(.semibold)).foregroundStyle(Color.accentC)))
                        VStack(spacing: 0) {
                            ForEach(Array(recent.enumerated()), id: \.element.id) { i, c in
                                NavigationLink(value: c) { ChatRowView(c: c).padding(.horizontal, 12).padding(.vertical, 10).contentShape(Rectangle()) }
                                    .buttonStyle(.plain)
                                if i < recent.count - 1 { Divider().padding(.leading, 56) }
                            }
                        }
                        .card()
                    }
                }
                .padding(.horizontal, 16).padding(.bottom, 24)
                .animation(.snappy, value: store.approvals.map(\.id))
                .animation(.snappy, value: store.working.map(\.id))
            }
            .onChange(of: goTo) { _, id in if let id { withAnimation { page.scrollTo(id, anchor: .top) }; goTo = nil } }
            }
            .background(BackdropView())
            .navigationTitle(greeting)
            .navigationDestination(for: ChatRow.self) { ChatDetail(chatId: $0.id) }
            .refreshable { await store.refresh() }
        }
    }

    var discover: some View {
        HStack(spacing: 10) {
            NavigationLink { DesignsView() } label: { door("Design studio", "Make and pick designs", "paintbrush.pointed.fill") }
            NavigationLink { NewsView() } label: { door("AI news", "Posts, models, articles", "newspaper.fill") }
        }.buttonStyle(.press)
    }
    func door(_ title: String, _ sub: String, _ icon: String) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Image(systemName: icon).font(.body.weight(.semibold)).foregroundStyle(Color.accentC)
            VStack(alignment: .leading, spacing: 1) {
                Text(title).font(.subheadline.weight(.semibold))
                Text(sub).font(.caption).foregroundStyle(Color.ink2).lineLimit(1).minimumScaleFactor(0.85)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(12)
        .card()
    }

    var stats: some View {
        Group {
            HStack(spacing: 10) {
                stat("\(store.approvals.count)", "Needs you", "hand.raised.fill", store.approvals.isEmpty ? .secondary : .waiting) { if store.approvals.isEmpty { tab = 1 } else { goTo = "needs" } }
                stat("\(store.working.count)", "Working", "bolt.fill", store.working.isEmpty ? .secondary : .working) { if store.working.isEmpty { tab = 1 } else { goTo = "working" } }
                stat("\(store.tasks.count)", "Tasks", "checklist", .accentC) { tab = 3 }
            }
        }
    }
    func stat(_ n: String, _ label: String, _ icon: String, _ c: Color, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(n).font(.title2.weight(.semibold).monospacedDigit()).contentTransition(.numericText())
                    Spacer()
                    Image(systemName: icon).font(.footnote.weight(.semibold)).foregroundStyle(c)
                }
                Text(label).font(.caption).foregroundStyle(Color.ink2)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(12)
            .card()
        }.buttonStyle(.press)
    }

    @ViewBuilder var usageStrip: some View {
        let u = store.state?.usage ?? []
        if !u.isEmpty {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    ForEach(u) { x in
                        Button { tab = 4 } label: {
                            HStack(spacing: 8) {
                                Ring(value: (x.session?.used ?? 0) / 100, color: Color.tint(x.color), size: 26, line: 4)
                                VStack(alignment: .leading, spacing: 0) {
                                    Text(x.account).font(.caption.weight(.semibold)).lineLimit(1)
                                    Text("\(percent(x.session)) · week \(percent(x.weekly))").font(.caption2.monospacedDigit()).foregroundStyle(Color.ink2)
                                }
                            }
                            .padding(.leading, 8).padding(.trailing, 12).padding(.vertical, 7)
                            .card(24)
                        }.buttonStyle(.press)
                            .accessibilityLabel("\(x.account): \(spoken("5 hour", x.session)), \(spoken("weekly", x.weekly))")
                    }
                }
                .padding(.vertical, 2)
            }
            .scrollClipDisabled()
        }
    }
}

/// "42%", or a dash when your Mac has no reading.
func percent(_ w: Win?) -> String { w.map { "\(Int($0.used))%" } ?? "–" }
func spoken(_ name: String, _ w: Win?) -> String { w.map { "\(name) limit, \(Int($0.used)) percent used" } ?? "\(name) limit, no reading" }

struct Ring: View {
    let value: Double; let color: Color; var size: CGFloat = 44; var line: CGFloat = 6
    var body: some View {
        let v = min(max(value, 0), 1)
        let c = v > 0.85 ? Color.bad : v > 0.6 ? Color.waiting : color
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
                else { Circle().fill(Color.tint(a.color)).frame(width: 8, height: 8) }
                VStack(alignment: .leading, spacing: 1) {
                    Text(a.title).font(.subheadline.weight(.semibold)).lineLimit(1)
                    Text("\(a.account) · \(a.folder)").font(.caption).foregroundStyle(Color.ink2).lineLimit(1)
                }
                Spacer()
                if !a.tool.isEmpty { Pill(text: a.tool, color: .waiting) }
            }
            let words = a.detail.isEmpty ? a.message : a.detail
            // Never cut without saying so: what you can't see could be what matters.
            let cut = words.count > 200 || words.split(separator: "\n", omittingEmptySubsequences: false).count > 5
            VStack(alignment: .leading, spacing: 0) {
                Text(words).font(.caption.monospaced()).lineLimit(cut && !expanded ? 5 : nil).frame(maxWidth: .infinity, alignment: .leading)
                if cut {
                    Button(expanded ? "Show less" : "Show all") { withAnimation(.snappy) { expanded.toggle() } }
                        .font(.caption.weight(.semibold)).tappable()
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 10).padding(.top, 10).padding(.bottom, cut ? 0 : 10)
            .background(Color.inset, in: RoundedRectangle(cornerRadius: 12))
            if !a.hasDetail {
                Text("The details didn't come through. Open this chat on your Mac to see what it wants before you allow it.")
                    .font(.caption).foregroundStyle(Color.ink2)
            }
            HStack(spacing: 8) {
                NavigationLink(value: store.chats.first { $0.id == a.chatId } ?? ChatRow(id: a.chatId, title: a.title, account: a.account, color: a.color, agent: "", folder: a.folder, state: "waiting", running: true, queue: nil, pausedUntil: nil, lastActive: nil)) {
                    Image(systemName: "text.bubble")
                }.buttonStyle(.glass).accessibilityLabel("Open chat")
                Button(role: .destructive) { decide(false) } label: { Text("Deny").frame(maxWidth: .infinity) }
                    .buttonStyle(.glass).foregroundStyle(.primary)
                // Never allow what you can't see.
                if a.hasDetail {
                    Button { decide(true) } label: { Text("Allow").bold().frame(maxWidth: .infinity).foregroundStyle(Look.current.light ? .white : .black) }
                        .buttonStyle(.glassProminent).tint(.working)
                }
            }
            .disabled(busy).controlSize(.large)
        }
        .padding(14)
        .card(22, tint: .waiting)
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
                Text(c.title).font(.body.weight(.medium)).lineLimit(1)
                Text("\(c.account) · \(c.folder)").lineLimit(1).font(.caption).foregroundStyle(Color.ink2)
            }
            Spacer(minLength: 6)
            if c.state == "waiting" { Pill(text: "needs you", color: .waiting) }
            else if let q = c.queue, !q.isEmpty { Pill(text: "\(q.count) queued", color: .accentC) }
            else if c.state == "working" { Pill(text: "working", color: .working) }
            else if let t = c.lastActive, t > 0 { Text(relative(Double(t))).font(.caption2).foregroundStyle(Color.ink3) }
        }
    }
}

// MARK: Chats

struct ChatsView: View {
    @EnvironmentObject var store: Store
    @State private var q = ""
    @State private var filter = "All"
    @State private var stopping: ChatRow?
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
                        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
                            if c.state == "working" {
                                Button { stopping = c } label: { Label("Stop", systemImage: "stop.fill") }.tint(.red)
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
            .confirmationDialog("Stop \(stopping?.title ?? "this chat")?", isPresented: Binding(get: { stopping != nil }, set: { if !$0 { stopping = nil } }), titleVisibility: .visible, presenting: stopping) { c in
                Button("Stop", role: .destructive) { Task { await store.act("Stopped") { try await API.shared.stop(c.id) } } }
            } message: { _ in Text("The agent stops in the middle of what it's doing. The chat stays.") }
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
                        let col = store.chats.first { $0.account == f }.map { Color.tint($0.color) }
                        Button { withAnimation(.snappy) { filter = f } } label: {
                            HStack(spacing: 5) {
                                if let col { Circle().fill(col).frame(width: 7, height: 7) }
                                Text(f).font(.footnote.weight(on ? .semibold : .regular))
                            }
                            .padding(.horizontal, 12).padding(.vertical, 7)
                            .glassEffect(on ? .regular.tint((col ?? .accentC).opacity(0.35)).interactive() : .regular.interactive(), in: Capsule())
                            .tappable()
                        }.buttonStyle(.plain).accessibilityAddTraits(on ? .isSelected : [])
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
    @State private var stopping = false
    /// Follow new output only while you're at the bottom, so you can read back while the agent works.
    @State private var atEnd = true
    /// Output came in while you were reading further up.
    @State private var unseen = false
    @State private var failed: String?
    @State private var tries = 0
    /// Artifacts this chat published.
    @State private var made: [API.Made] = []
    @State private var look: API.Made?
    var chat: ChatRow? { store.chats.first { $0.id == chatId } }
    /// Archived or deleted on the Mac while it was open here.
    var closed: Bool { store.state != nil && chat == nil }

    var body: some View {
        ScrollViewReader { proxy in
            ScrollView {
                VStack(spacing: 10) {
                    if let a = store.approval(for: chatId) { ApprovalCard(a: a) }
                    if text.isEmpty, !loaded, let failed {
                        LoadError(text: failed) { self.failed = nil; tries += 1 }.padding(.top, 100)
                    } else if text.isEmpty {
                        VStack(spacing: 10) {
                            if loaded { Image(systemName: "text.bubble").font(.system(size: 34, weight: .light)).foregroundStyle(Color.ink2) } else { ProgressView() }
                            Text(loaded ? "No output yet" : "Loading output…").font(.headline)
                            if loaded, !closed { Text("Send a message and Corral starts this chat on your Mac.").font(.subheadline).foregroundStyle(Color.ink2).multilineTextAlignment(.center) }
                        }.frame(maxWidth: .infinity).padding(.top, 120).padding(.horizontal, 30)
                    } else {
                        Transcript(text: text, shell: ["shell", "ssh"].contains(chat?.agent ?? ""))
                        if !made.isEmpty {
                            VStack(alignment: .leading, spacing: 8) {
                                Text("Made in this chat").font(.footnote.weight(.semibold)).foregroundStyle(Color.ink2)
                                ScrollView(.horizontal, showsIndicators: false) {
                                    LazyHStack(alignment: .top, spacing: 12) { ForEach(made) { m in MadeCard(made: m) { look = m } } }
                                }.scrollClipDisabled()
                            }.padding(.top, 6)
                        }
                    }
                    Color.clear.frame(height: 1).id("end")
                }
                .padding(.horizontal, 12).padding(.top, 8)
            }
            .defaultScrollAnchor(.bottom)
            .defaultScrollAnchor(atEnd ? .bottom : .top, for: .sizeChanges)
            .onScrollPhaseChange { _, phase, c in
                let g = c.geometry
                atEnd = phase == .idle ? g.visibleRect.maxY >= g.contentSize.height - 60 : phase == .animating && atEnd
                if atEnd { unseen = false }
            }
            .overlay(alignment: .bottom) {
                if unseen {
                    Button { atEnd = true; unseen = false; withAnimation(.easeOut(duration: 0.25)) { proxy.scrollTo("end", anchor: .bottom) } } label: {
                        Label("New output", systemImage: "arrow.down").font(.footnote.weight(.semibold)).frame(minHeight: 28)
                    }
                    .buttonStyle(.glass).padding(.bottom, 8)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
                }
            }
            .onChange(of: text) { _, _ in guard atEnd else { withAnimation(.snappy) { unseen = true }; return }; withAnimation(.easeOut(duration: 0.2)) { proxy.scrollTo("end", anchor: .bottom) } }
            .scrollDismissesKeyboard(.interactively)
        }
        .safeAreaInset(edge: .bottom) {
            if closed {
                Label("This chat was closed on your Mac", systemImage: "archivebox").font(.subheadline).foregroundStyle(Color.ink2)
                    .padding(.horizontal, 16).padding(.vertical, 11).glassEffect(.regular, in: Capsule()).padding(.bottom, 10)
            } else { composer }
        }
        // Not for a chat that never loaded: that says so itself.
        .safeAreaInset(edge: .top) { if loaded { ConnectionBanner().padding(.horizontal, 12).padding(.top, 4) } }
        .background(BackdropView())
        .onAppear { if draft.isEmpty { draft = store.drafts[chatId] ?? "" } }
        .onDisappear { store.drafts[chatId] = draft }
        .navigationBarTitleDisplayMode(.inline)
        .toolbar(.hidden, for: .tabBar)
        .toolbar {
            ToolbarItem(placement: .principal) {
                VStack(spacing: 1) {
                    HStack(spacing: 6) {
                        if let c = chat { PixelLogo(key: Logo.key(agent: c.agent, provider: c.provider), size: 14, tint: Color.tint(c.color)) }
                        Text(chat?.title ?? "Chat").font(.subheadline.weight(.semibold)).lineLimit(1)
                    }
                    HStack(spacing: 5) { StateDot(state: store.error == nil ? chat?.state ?? "idle" : "idle"); Text(label).font(.caption2).foregroundStyle(Color.ink2) }
                }
            }
            ToolbarItem(placement: .topBarTrailing) {
                Button { showSummary = true } label: { Image(systemName: "list.bullet.rectangle.portrait") }.accessibilityLabel("Summary")
            }
            if chat?.state == "working" {
                ToolbarItem(placement: .topBarTrailing) {
                    Button(role: .destructive) { stopping = true } label: { Image(systemName: "stop.fill") }
                        .tint(.red).accessibilityLabel("Stop")
                        .confirmationDialog("Stop \(chat?.title ?? "this chat")?", isPresented: $stopping, titleVisibility: .visible) {
                            Button("Stop", role: .destructive) { Task { await store.act("Stopped") { try await API.shared.stop(chatId) } } }
                        } message: { Text("The agent stops in the middle of what it's doing. The chat stays.") }
                }
            }
        }
        .sensoryFeedback(.impact(weight: .light), trigger: sent)
        .sheet(isPresented: $showSummary) { SummarySheet(chatId: chatId, title: chat?.title ?? "Chat").presentationDetents([.medium, .large]).presentationDragIndicator(.visible) }
        .fullScreenCover(item: $look) { MadeView(made: $0) }
        // On opening the chat and after each of its turns: that's when there is something new.
        .task(id: "\(chatId) \(chat?.state ?? "")") {
            guard chat?.agent == "claude" else { return }
            #if DEBUG
            if MadeDemo.on { made = MadeDemo.list; return }
            #endif
            if let m = try? await API.shared.made().filter({ $0.chatId == chatId }), m != made { withAnimation(.snappy) { made = m } }
        }
        .task(id: "\(chatId) \(tries)") {
            while !Task.isCancelled {
                do {
                    let r = try await API.shared.live(chatId, rev: rev)
                    if r.changed { text = r.text ?? ""; rev = r.rev }
                    failed = nil
                    withAnimation { loaded = true }
                } catch { if !Task.isCancelled { failed = error.localizedDescription } }
                // Live output every 2 s while the agent works, 8 s when it's idle.
                try? await Task.sleep(for: .seconds(chat?.state == "idle" ? 8 : 2))
            }
        }
    }

    var label: String {
        if store.error != nil { return "Not connected" }
        if closed { return "Closed" }
        return switch chat?.state { case "working": "Working"; case "waiting": "Needs you"; default: chat?.running == true ? "Ready" : "Stopped" }
    }

    var composer: some View {
        VStack(spacing: 8) {
            if let q = chat?.queue, !q.isEmpty {
                Label("\(q.count) prompt\(q.count == 1 ? "" : "s") queued for after this turn", systemImage: "text.badge.plus")
                    .font(.caption).foregroundStyle(Color.ink2).frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 6)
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
                                    .tappable()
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
                            .font(.body.bold()).frame(width: 44, height: 44)
                            .foregroundStyle(empty ? Color.ink2 : Color.onAccent)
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
        // The button's menu works while a message is on its way: never send it twice.
        guard !t.isEmpty, !sending else { return }
        sending = true
        Task {
            let ok = await store.act(queue ? "Queued" : "Sent") { try await API.shared.prompt(chatId, t, queue: queue) }
            // What you typed while it was sending stays.
            // You may have left this chat meanwhile: its kept draft goes too.
            if ok { if store.drafts[chatId]?.trimmingCharacters(in: .whitespacesAndNewlines) == t { store.drafts[chatId] = nil }; if draft.trimmingCharacters(in: .whitespacesAndNewlines) == t { draft = "" }; sent += 1; atEnd = true; unseen = false }
            sending = false
        }
    }
}

// MARK: Tasks

struct TasksView: View {
    @EnvironmentObject var store: Store
    @State private var adding = false
    @State private var agents: API.AgentsPayload?
    /// One missed answer keeps what was there.
    func loadAgents() async { if let a = try? await API.shared.agents() { agents = a } }
    @ViewBuilder var agentSections: some View {
        if let a = agents, !a.agents.isEmpty {
            Section {
                ForEach(a.agents) { ag in
                    HStack(spacing: 12) {
                        PixelLogo(key: Logo.key(agent: ag.agent, provider: nil), size: 16)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(ag.name).font(.subheadline)
                            Text([ag.model, ag.schedule.map { _ in "scheduled" }, ag.folder.map { ($0 as NSString).lastPathComponent }].compactMap { $0 }.joined(separator: " · "))
                                .font(.caption).foregroundStyle(Color.ink2)
                        }
                        Spacer()
                        if ag.folder != nil {
                            Button { Task { await store.act("Started \(ag.name)") { try await API.shared.runAgent(ag.id) }; await loadAgents() } } label: { Image(systemName: "play.fill").foregroundStyle(Color.accentC).tappable() }
                                .buttonStyle(.borderless).accessibilityLabel("Run \(ag.name)")
                        }
                    }
                    .listRowBackground(Color.card)
                }
            } header: { head("Saved agents") }
        }
        if let runs = agents?.runs.prefix(6), !runs.isEmpty {
            Section {
                ForEach(Array(runs)) { r in
                    HStack {
                        Circle().fill(r.running ? Color.working : (r.outcome?.hasPrefix("skipped") ?? false) ? Color.ink2 : Color.accentC).frame(width: 7, height: 7)
                        Text(r.name).font(.subheadline)
                        Spacer()
                        Text(r.running ? "working…" : r.outcome ?? r.changes ?? "no changes").font(.caption).foregroundStyle(Color.ink2).lineLimit(1)
                    }
                    .listRowBackground(Color.card)
                }
            } header: { head("Agent results") }
        }
    }
    func head(_ s: String) -> some View { Text(s).font(.subheadline.weight(.semibold)).foregroundStyle(Color.ink2).textCase(nil).lineLimit(1) }
    /// Yours; what chats left undone is listed per chat below.
    var todo: [TaskRow] { store.tasks.filter { $0.status != "running" && $0.from == nil } }
    var left: [(id: String, title: String, tasks: [TaskRow])] {
        var out: [(id: String, title: String, tasks: [TaskRow])] = []
        for t in store.tasks where t.status != "running" {
            guard let f = t.from else { continue }
            if let i = out.firstIndex(where: { $0.id == f }) { out[i].tasks.append(t) } else { out.append((f, t.fromTitle ?? "a chat", [t])) }
        }
        return out
    }
    var running: [TaskRow] { store.tasks.filter { $0.status == "running" } }
    var body: some View {
        NavigationStack {
            List {
                if store.error != nil { ConnectionBanner().listRowBackground(Color.clear).listRowSeparator(.hidden) }
                if !running.isEmpty {
                    Section { ForEach(running) { TaskLine(t: $0) } } header: { head("Running") }
                }
                if !todo.isEmpty { Section {
                    ForEach(todo) { TaskLine(t: $0) }
                } header: {
                    HStack { head("To do"); Spacer(); if todo.count > 1 { Button("Start all") { Task { await store.act("Starting \(todo.count) tasks") { try await API.shared.startTask(nil) } } }.font(.subheadline.weight(.semibold)).foregroundStyle(Color.accentC).textCase(nil) } }
                } }
                ForEach(left, id: \.id) { g in
                    Section {
                        ForEach(g.tasks) { TaskLine(t: $0) }
                    } header: {
                        HStack {
                            head("Left in \(g.title)")
                            Spacer()
                            let n = g.tasks.filter { $0.yours != true }.count
                            if n > 1 && store.chats.contains(where: { $0.id == g.id }) {
                                Button("Continue all") { Task { await store.act("\(g.title) goes on with \(n) things") { try await API.shared.continueLeft(g.id) } } }.font(.subheadline.weight(.semibold)).foregroundStyle(Color.accentC).textCase(nil)
                            }
                        }
                    }
                }
                agentSections
            }
            .listStyle(.insetGrouped)
            .scrollContentBackground(.hidden)
            .background(BackdropView())
            .animation(.snappy, value: store.tasks.map(\.id))
            .overlay { if store.state != nil && store.tasks.isEmpty && (agents?.agents.isEmpty ?? true) { ContentUnavailableView { Label("No tasks", systemImage: "checklist") } description: { Text("What your chats leave undone lands here by itself. You can also add a task for an agent to pick up on your Mac.") } actions: { Button("Add a task") { adding = true }.buttonStyle(.glassProminent) } } }
            .navigationTitle("Tasks")
            .toolbar { Button { adding = true } label: { Image(systemName: "plus") }.accessibilityLabel("Add task") }
            .sheet(isPresented: $adding) { AddTask().presentationDetents([.medium, .large]) }
            .refreshable { await store.refresh(); await loadAgents() }
            // Runs end while you watch.
            .task { while !Task.isCancelled { await loadAgents(); try? await Task.sleep(for: .seconds(agents?.runs.contains { $0.running } == true ? 5 : 30)) } }
        }
    }
}

struct TaskLine: View {
    @EnvironmentObject var store: Store
    let t: TaskRow
    @State private var merging = false
    var body: some View {
        HStack(spacing: 12) {
            Image(systemName: t.status == "running" ? "circle.dotted.circle.fill" : "circle").font(.title3)
                .foregroundStyle(t.status == "running" ? Color.working : Color.ink2)
                .symbolEffect(.rotate, isActive: t.status == "running")
            VStack(alignment: .leading, spacing: 3) {
                Text(t.title).font(.subheadline).lineLimit(2)
                HStack(spacing: 6) {
                    if t.yours == true {
                        Image(systemName: "person.fill").font(.caption2).foregroundStyle(Color.ink2).accessibilityHidden(true)
                        Text("For you").font(.caption).foregroundStyle(Color.ink2)
                    } else {
                        PixelLogo(key: Logo.key(agent: t.agent, provider: nil), size: 12)
                        Text(t.agent == "codex" ? "Codex" : "Claude Code").font(.caption).foregroundStyle(Color.ink2)
                    }
                    if let n = t.note, !n.isEmpty { Text("· \(n)").font(.caption).foregroundStyle(Color.ink3).lineLimit(1) }
                }
            }
            Spacer()
            if t.status != "running" && t.yours == true {
                Button { Task { await store.act("Done") { try await API.shared.doneTask(t.id, merge: false) } } } label: { Image(systemName: "checkmark").fontWeight(.semibold).foregroundStyle(Color.accentC).tappable() }
                    .buttonStyle(.borderless).accessibilityLabel("Mark \(t.title) done")
            } else if t.status != "running" {
                Button { Task { await store.act("Started") { try await API.shared.startTask(t.id) } } } label: { Image(systemName: "play.fill").foregroundStyle(Color.accentC).tappable() }
                    .buttonStyle(.borderless).accessibilityLabel("Start \(t.title)")
            }
        }
        .listRowBackground(Color.card)
        .swipeActions(edge: .trailing, allowsFullSwipe: false) {
            if t.status != "running" {
                Button("Remove", role: .destructive) { Task { await store.act("Removed") { try await API.shared.removeTask(t.id) } } }
            } else {
                Button("Done") { Task { await store.act("Marked done") { try await API.shared.doneTask(t.id, merge: false) } } }.tint(.accentC)
                Button("Merge") { merging = true }.tint(.working)
            }
        }
        .confirmationDialog("Merge \(t.title)?", isPresented: $merging, titleVisibility: .visible) {
            Button("Merge and mark done") {
                Task {
                    // Say what your Mac says happened, not just that it answered.
                    var said: String?
                    if await store.act("Merged and done", { said = try await API.shared.doneTask(t.id, merge: true) }), let said { store.show(said) }
                }
            }
        } message: { Text("Its changes go into the branch it started from.") }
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
                    if let e = loadError { Text(e).font(.footnote).foregroundStyle(Color.warn) }
                    else if folders.isEmpty { Text("Loading your project folders…").foregroundStyle(Color.ink2) }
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
                            var started = true
                            let ok = await store.act(startNow ? "Task started" : "Task added") { started = try await API.shared.addTask(title: title, prompt: prompt, folder: folder, agent: agent, start: startNow) }
                            if ok && !started { store.show("Task added, but it didn't start. Try Start in Tasks.", stays: true) }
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
        .overlay(alignment: .top) { ToastView() }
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
                    SectionHeader(title: "Usage")
                    let usage = store.state?.usage ?? []
                    if usage.isEmpty {
                        Label("Usage shows up after an account runs a chat.", systemImage: "gauge.with.dots.needle.0percent")
                            .font(.subheadline).foregroundStyle(Color.ink2)
                            .frame(maxWidth: .infinity, alignment: .leading).padding(14)
                            .card()
                    } else {
                        VStack(spacing: 0) {
                            ForEach(Array(usage.enumerated()), id: \.element.id) { i, u in
                                usageRow(u)
                                if i < usage.count - 1 { Divider().padding(.leading, 14) }
                            }
                        }
                        .card()
                    }
                    let paused = store.chats.filter { ($0.pausedUntil ?? 0) > 0 }
                    if !paused.isEmpty {
                        SectionHeader(title: "Paused at a limit", count: paused.count)
                        VStack(alignment: .leading, spacing: 8) {
                            ForEach(paused) { c in ChatRowView(c: c) }
                            Button("Continue all now") { Task { await store.act("Continuing paused chats") { try await API.shared.continueAll() } } }
                                .buttonStyle(.glassProminent).frame(maxWidth: .infinity)
                        }
                        .padding(12).card()
                    }
                    SectionHeader(title: "Look")
                    LookPicker()
                    SectionHeader(title: "Alerts")
                    Label("Corral tells you about new requests while it's open. iOS pauses it in the background, so open it to see what needs you.", systemImage: "bell.badge")
                        .font(.footnote).foregroundStyle(Color.ink2)
                        .frame(maxWidth: .infinity, alignment: .leading).padding(14)
                        .card()
                    SectionHeader(title: "Connection")
                    VStack(spacing: 0) {
                        row("Mac", API.shared.base?.host() ?? "—", icon: "laptopcomputer")
                        Divider().padding(.leading, 44)
                        row("Last update", store.lastSync.map { $0.formatted(date: .omitted, time: .standard) } ?? "—", icon: "arrow.triangle.2.circlepath")
                        Divider().padding(.leading, 44)
                        Button(role: .destructive) { confirmUnpair = true } label: {
                            Label("Unpair this phone", systemImage: "iphone.slash").frame(maxWidth: .infinity, alignment: .leading).padding(14)
                        }.foregroundStyle(Color.bad)
                    }
                    .card()
                }
                .padding(.horizontal, 16).padding(.bottom, 24)
            }
            .background(BackdropView())
            .navigationTitle("Settings")
            .refreshable { await store.refresh() }
            .confirmationDialog("Unpair this phone?", isPresented: $confirmUnpair, titleVisibility: .visible) {
                Button("Unpair", role: .destructive) { Task { await store.unpair() } }
            } message: { Text("You'll need a new pairing link from Corral on your Mac.") }
        }
    }
    func usageRow(_ u: Usage) -> some View {
        HStack(spacing: 14) {
            VStack(alignment: .leading, spacing: 2) {
                Text(u.account).font(.body.weight(.medium)).lineLimit(1)
                if let r = u.session?.resetsAt, r > 0 { Text("resets \(relative(r))").font(.caption).foregroundStyle(Color.ink2) }
            }
            Spacer(minLength: 8)
            gauge("5 hours", "5 hour", u.session, Color.tint(u.color))
            gauge("Week", "weekly", u.weekly, Color.tint(u.color))
        }
        .padding(.horizontal, 14).padding(.vertical, 12)
    }
    func gauge(_ label: String, _ said: String, _ w: Win?, _ c: Color) -> some View {
        VStack(spacing: 4) {
            ZStack {
                Ring(value: (w?.used ?? 0) / 100, color: c, size: 46, line: 5)
                Text(percent(w)).font(.caption2.weight(.semibold).monospacedDigit()).minimumScaleFactor(0.7).lineLimit(1).frame(maxWidth: 34).contentTransition(.numericText())
            }
            Text(label).font(.caption2).foregroundStyle(Color.ink2)
        }
        .frame(minWidth: 54)
        .accessibilityElement(children: .ignore).accessibilityLabel(spoken(said, w))
    }
    func row(_ k: String, _ v: String, icon: String) -> some View {
        HStack(spacing: 12) {
            Image(systemName: icon).foregroundStyle(Color.ink2).frame(width: 20)
            Text(k)
            Spacer()
            Text(v).foregroundStyle(Color.ink2).monospacedDigit()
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
                Label((a.project as NSString).lastPathComponent, systemImage: "folder.fill").font(.caption.weight(.medium)).foregroundStyle(Color.ink2)
                if !a.changed.isEmpty {
                    Text("\(a.changed.count) file\(a.changed.count == 1 ? "" : "s")").font(.caption).foregroundStyle(Color.ink2)
                    Text("+\(a.changed.reduce(0) { $0 + $1.added })").font(.caption.monospacedDigit()).foregroundStyle(Color.working)
                    Text("−\(a.changed.reduce(0) { $0 + $1.deleted })").font(.caption.monospacedDigit()).foregroundStyle(Color.bad)
                }
                Spacer()
                if expanded && !a.changed.isEmpty {
                    Button { withAnimation(.snappy) { open.toggle() } } label: {
                        Image(systemName: "chevron.down").rotationEffect(.degrees(open ? 180 : 0)).tappable()
                    }.font(.caption).buttonStyle(.plain).foregroundStyle(Color.ink2).padding(.vertical, -12)
                        .accessibilityLabel(open ? "Hide changed files" : "Show changed files")
                }
            }
            // The last step stays on file after a turn: only show one that's going on.
            if !a.action.isEmpty, a.state == "working" {
                HStack(spacing: 6) {
                    Image(systemName: "sparkle").font(.caption2).foregroundStyle(Color.working).symbolEffect(.pulse)
                    Text("\(a.tool) · \(a.file.map { ($0 as NSString).lastPathComponent } ?? a.action)")
                        .font(.caption.monospaced()).foregroundStyle(Color.ink2).lineLimit(1)
                }
            }
            if open {
                ForEach(a.changed.prefix(30), id: \.self) { f in
                    HStack(spacing: 6) {
                        Text(f.status == "??" ? "new" : f.status).font(.caption2.bold()).foregroundStyle(f.status == "M" ? Color.warn : f.status == "D" ? Color.bad : Color.working).frame(width: 30, alignment: .leading)
                        Text(f.path).font(.caption.monospaced()).lineLimit(1).truncationMode(.head)
                        Spacer()
                        Text("+\(f.added) −\(f.deleted)").font(.caption2.monospacedDigit()).foregroundStyle(Color.ink2)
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
                            Text(l.name).font(.caption.weight(.medium)).fontDesign(l.design).foregroundStyle(look == l.rawValue ? Color.primary : Color.ink2)
                        }
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(l.name)
                    .accessibilityAddTraits(look == l.rawValue ? .isSelected : [])
                }
            }.padding(12)
        }
        .clipShape(RoundedRectangle(cornerRadius: min(20, Look.current.radius), style: .continuous))
        .card()
    }
}


/// A chat's output as messages: "You:" lines as your bubbles, the agent's replies as plain readable text.
struct Transcript: View {
    let text: String
    /// A terminal: fixed-width letters, and nothing in it is formatting.
    var shell = false
    struct Msg: Identifiable { let id: Int; let mine: Bool; let body: String }
    /// Messages say who's speaking. Without that it's what an agent's screen shows, as it stands there.
    var screen: Bool { shell || !["You: ", "Claude: ", "AI: "].contains { text.hasPrefix($0) || text.contains("\n\n" + $0) } }
    var msgs: [Msg] {
        var out: [Msg] = []
        var mine = false
        for (i, block) in text.components(separatedBy: "\n\n").enumerated() {
            let b = block.components(separatedBy: "\n")
                .filter { l in let t = l.trimmingCharacters(in: .whitespaces); return !(t.hasPrefix("[") && t.hasSuffix("]") && !t.contains(" ")) && !t.allSatisfy({ "─━│┃┌┐└┘├┤┬┴┼╭╮╯╰ ".contains($0) }) || t.isEmpty }
                .joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
            if b == "Claude:" || b == "AI:" { mine = false }
            if b.isEmpty || b == "Claude:" || b == "AI:" { continue }
            if b.hasPrefix("You: ") { mine = true; out.append(.init(id: i, mine: true, body: String(b.dropFirst(5)))); continue }
            var body = b
            for p in ["Claude: ", "AI: "] where body.hasPrefix(p) { body = String(body.dropFirst(p.count)); mine = false }
            // A paragraph without a name belongs to whoever was speaking.
            if let last = out.last, last.mine == mine { out[out.count - 1] = .init(id: last.id, mine: mine, body: last.body + "\n\n" + body) }
            else { out.append(.init(id: i, mine: mine, body: body)) }
        }
        return out
    }
    var body: some View {
        if screen {
            Text(verbatim: text)
                .font(shell ? .footnote.monospaced() : .callout).lineSpacing(shell ? 2 : 4)
                .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 6)
                .textSelection(.enabled)
        } else { messages }
    }
    private var messages: some View {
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
    @State private var failed: String?

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    if let s {
                        ConnectionBanner()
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
                                        .font(.callout).foregroundStyle(t.status == "completed" ? Color.ink2 : Color.primary)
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
                                            Text((f.path as NSString).deletingLastPathComponent).font(.caption).foregroundStyle(Color.ink2).lineLimit(1)
                                            Spacer()
                                            Text("+\(f.added)").foregroundStyle(Color.working).font(.caption.monospacedDigit())
                                            Text("−\(f.deleted)").foregroundStyle(Color.bad).font(.caption.monospacedDigit())
                                        }
                                    }.buttonStyle(.plain)
                                    if openFile == f.path { diff(for: f.path, in: s.diff) }
                                }
                            }
                        }
                        if let r = s.reply, !r.isEmpty {
                            section("Last reply") { Text(LocalizedStringKey(r)).font(.callout).lineSpacing(3).textSelection(.enabled) }
                        }
                    } else if let failed {
                        LoadError(text: failed) { self.failed = nil; Task { await load() } }.padding(.top, 60)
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
        .overlay(alignment: .top) { ToastView() }
        .inked()
        .task {
            while !Task.isCancelled { await load(); try? await Task.sleep(for: .seconds(4)) }
        }
    }

    func load() async {
        let x: API.Summary
        do { x = try await API.shared.summary(chatId); failed = nil } catch { if !Task.isCancelled { failed = error.localizedDescription }; return }
        // Picks belong to the question they were made on.
        if x.question?.question != s?.question?.question || x.question?.options != s?.question?.options { picked = [] }
        withAnimation(.snappy) { s = x }
    }

    @ViewBuilder func section<C: View>(_ title: String, @ViewBuilder _ c: () -> C) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title).font(.subheadline.weight(.semibold)).foregroundStyle(Color.ink2)
            VStack(alignment: .leading, spacing: 8) { c() }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(14)
                .card(18)
        }
    }

    /// The diff lines of one file, coloured, capped so a big file doesn't flood the sheet.
    func diff(for path: String, in all: String) -> some View {
        let parts = all.components(separatedBy: "diff --git ")
        let mine = parts.first { $0.contains(" b/\(path)") } ?? ""
        let lines = mine.components(separatedBy: "\n").filter { ($0.hasPrefix("+") || $0.hasPrefix("-")) && !$0.hasPrefix("+++") && !$0.hasPrefix("---") }.prefix(60)
        return VStack(alignment: .leading, spacing: 1) {
            if lines.isEmpty { Text("No preview for this file.").font(.caption).foregroundStyle(Color.ink2) }
            ForEach(Array(lines.enumerated()), id: \.offset) { _, l in
                Text(l).font(.caption2.monospaced()).lineLimit(4)
                    .foregroundStyle(l.hasPrefix("+") ? Color.working : Color.bad)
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
            // Several questions at once come without choices: which one is on screen can't be told from here.
            if q.options.isEmpty { Text("Answer on your Mac").font(.caption).foregroundStyle(Color.ink2) }
            else if multi { Text("Pick any that apply").font(.caption).foregroundStyle(Color.ink2) }
            ForEach(Array(q.options.enumerated()), id: \.offset) { i, o in
                Button {
                    if multi { if picked.contains(i) { picked.remove(i) } else { picked.insert(i) } }
                    else { send(["\(i + 1)"], q) }
                } label: {
                    HStack(alignment: .top, spacing: 10) {
                        Image(systemName: multi ? (picked.contains(i) ? "checkmark.square.fill" : "square") : "\(i + 1).circle.fill")
                            .foregroundStyle(Color.accentC).font(.title3)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(o.label).font(.callout.weight(.medium))
                            if let d = o.description, !d.isEmpty { Text(d).font(.caption).foregroundStyle(Color.ink2) }
                        }
                        Spacer(minLength: 0)
                    }
                    .padding(10).frame(maxWidth: .infinity, alignment: .leading)
                    .background(picked.contains(i) ? Color.accentC.opacity(0.15) : Color.inset, in: RoundedRectangle(cornerRadius: 12))
                }.buttonStyle(.plain).disabled(busy)
            }
            if multi, !q.options.isEmpty {
                Button { send(picked.sorted().map { "\($0 + 1)" } + ["right", "enter"], q) } label: {
                    Text(picked.isEmpty ? "Pick at least one" : "Send \(picked.count) answer\(picked.count == 1 ? "" : "s")").frame(maxWidth: .infinity)
                }
                .buttonStyle(.glassProminent).disabled(picked.isEmpty || busy)
            }
        }
    }

    func send(_ keys: [String], _ q: API.Summary.Question) {
        busy = true
        Task {
            if await store.act("Answered", { try await API.shared.answer(chatId, keys: keys, since: q.since) }) { picked = [] }
            try? await Task.sleep(for: .seconds(1)); await load(); busy = false
        }
    }
}
