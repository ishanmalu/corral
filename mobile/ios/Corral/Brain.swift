import SwiftUI

/// The phone's Brain: your Mac in the middle, projects around it, each chat beside its project.
/// Working chats send light along their links; tap a chat to open it. Below: what each live agent is doing.
struct BrainView: View {
    @EnvironmentObject var store: Store
    @State private var liveOnly = false
    @State private var picked: ChatRow?
    @Environment(\.scenePhase) private var scenePhase
    @ScaledMetric(relativeTo: .caption2) private var tall = 380.0
    @Environment(\.accessibilityReduceMotion) private var still
    /// What the graph has no room for.
    var hidden: Int { store.chats.filter { !liveOnly || $0.state != "idle" }.count - projects.reduce(0) { $0 + $1.chats.count } }
    var anyLive: Bool { store.chats.contains { $0.state != "idle" } }

    struct Project: Identifiable { let id: String; var chats: [ChatRow] }

    var projects: [Project] {
        var map: [String: [ChatRow]] = [:]
        for c in store.chats where !liveOnly || c.state != "idle" { map[c.folder, default: []].append(c) }
        let rank: (ChatRow) -> Int = { $0.state == "waiting" ? 0 : $0.state == "working" ? 1 : 2 }
        return map.map { Project(id: $0.key, chats: $0.value.sorted { rank($0) < rank($1) }.prefix(5).map { $0 }) }
            .sorted { a, b in
                let la = a.chats.map(rank).min() ?? 3, lb = b.chats.map(rank).min() ?? 3
                if la != lb { return la < lb }
                return (a.chats.compactMap(\.lastActive).max() ?? 0) > (b.chats.compactMap(\.lastActive).max() ?? 0)
            }
            .prefix(7).map { $0 }
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 14) {
                    ConnectionBanner()
                    graph.frame(height: min(tall, 620))
                    legend
                    if hidden > 0 {
                        Text("\(hidden) more chat\(hidden == 1 ? "" : "s") in Chats. This shows the busiest ones.").font(.caption).foregroundStyle(Color.ink2)
                    }
                    if !store.activity.isEmpty {
                        VStack(alignment: .leading, spacing: 8) {
                            SectionHeader(title: "Live", count: store.activity.count)
                            ForEach(store.activity) { a in
                                if let c = store.chats.first(where: { $0.id == a.chatId }) {
                                    NavigationLink(value: c) {
                                        VStack(alignment: .leading, spacing: 6) {
                                            HStack(spacing: 8) {
                                                AgentBadge(agent: c.agent, provider: c.provider, size: 22, color: c.color)
                                                Text(c.title).font(.subheadline.weight(.semibold)).lineLimit(1)
                                                Spacer()
                                                StateDot(state: c.state)
                                            }
                                            ActivityStrip(a: a, expanded: true, plain: true)
                                        }
                                        .padding(12)
                                        .card()
                                    }.buttonStyle(.press)
                                }
                            }
                        }
                    } else if store.state != nil {
                        Label("No agent is changing files right now.", systemImage: "moon.zzz")
                            .font(.footnote).foregroundStyle(Color.ink2).padding(.top, 4)
                    }
                }
                .padding(.horizontal, 16).padding(.bottom, 24)
            }
            .background(BackdropView())
            .navigationTitle("Brain")
            .toolbar {
                ToolbarItem(placement: .topBarTrailing) {
                    Button { withAnimation(.snappy) { liveOnly.toggle() } } label: {
                        Image(systemName: liveOnly ? "bolt.circle.fill" : "bolt.circle")
                    }.accessibilityLabel(liveOnly ? "Show all chats" : "Show live chats only")
                }
            }
            .navigationDestination(for: ChatRow.self) { ChatDetail(chatId: $0.id) }
            .refreshable { await store.refresh() }
            .sensoryFeedback(.selection, trigger: liveOnly)
        }
    }

    // MARK: Graph

    var graph: some View {
        GeometryReader { g in
            let size = g.size
            let center = CGPoint(x: size.width / 2, y: size.height / 2)
            let ps = projects
            let R = min(size.width, size.height) * 0.34
            let spots = layout(ps, center: center, R: R)
            ZStack {
                // Sparks only move while an agent is live, at 30 fps; otherwise the graph is a still image.
                TimelineView(.animation(minimumInterval: 1.0 / 30, paused: !anyLive || still || scenePhase != .active)) { t in
                    Canvas { ctx, _ in
                        let time = t.date.timeIntervalSinceReferenceDate
                        for (i, p) in ps.enumerated() {
                            let pp = spots.project[i]
                            var path = Path(); path.move(to: center); path.addLine(to: pp)
                            let live = p.chats.contains { $0.state != "idle" }
                            ctx.stroke(path, with: .color(Color.primary.opacity(live ? 0.22 : 0.08)), lineWidth: live ? 1.5 : 1)
                            for (j, c) in p.chats.enumerated() {
                                let cp = spots.chats[i][j]
                                var l = Path(); l.move(to: pp); l.addLine(to: cp)
                                let col = Color.tint(c.color)
                                ctx.stroke(l, with: .color(c.state == "idle" ? Color.primary.opacity(0.07) : col.opacity(0.55)), lineWidth: 1)
                                if c.state != "idle" {
                                    // A spark running from the chat to its project, then on to the Mac.
                                    let k = (time * 0.6 + Double(j) * 0.3).truncatingRemainder(dividingBy: 1)
                                    let a = k < 0.5 ? lerp(cp, pp, k * 2) : lerp(pp, center, (k - 0.5) * 2)
                                    let r: CGFloat = 3
                                    ctx.fill(Path(ellipseIn: CGRect(x: a.x - r, y: a.y - r, width: r * 2, height: r * 2)), with: .color(c.state == "waiting" ? .waiting : col))
                                }
                            }
                        }
                    }
                }
                // The Mac.
                VStack(spacing: 2) {
                    Image(systemName: "laptopcomputer").font(.system(size: 20, weight: .medium))
                    Text("\(store.working.count) live").font(.caption2.weight(.semibold)).foregroundStyle(Color.ink2)
                        .contentTransition(.numericText())
                }
                .frame(width: 70, height: 70)
                .glassEffect(.regular.tint(Color.accentC.opacity(0.25)), in: Circle())
                .position(center)

                ForEach(Array(ps.enumerated()), id: \.element.id) { i, p in
                    let live = p.chats.contains { $0.state != "idle" }
                    Text(p.id)
                        .font(.caption2.weight(.semibold)).lineLimit(1)
                        .padding(.horizontal, 9).padding(.vertical, 5)
                        .glassEffect(live ? .regular.tint(Color.working.opacity(0.18)) : .regular, in: Capsule())
                        .frame(maxWidth: 120 * max(1, min(tall / 380, 1.5)))
                        .position(spots.project[i])
                        .transition(.scale.combined(with: .opacity))
                    ForEach(Array(p.chats.enumerated()), id: \.element.id) { j, c in
                        Button { picked = c } label: {
                            AgentBadge(agent: c.agent, provider: c.provider, size: 26, color: c.color)
                                .overlay(alignment: .bottomTrailing) { StateDot(state: c.state).offset(x: 3, y: 3) }
                                .opacity(c.state == "idle" ? 0.6 : 1)
                                .tappable()
                        }
                        .buttonStyle(.plain)
                        .position(spots.chats[i][j])
                        .transition(.scale.combined(with: .opacity))
                        .accessibilityLabel("\(c.title), \(c.state)")
                    }
                }
                if ps.isEmpty && store.state != nil {
                    Text(liveOnly ? "Nothing live right now" : "No chats yet")
                        .font(.footnote).foregroundStyle(Color.ink2).offset(y: 60)
                }
            }
            .animation(.spring(response: 0.5, dampingFraction: 0.8), value: ps.map(\.id))
        }
        .navigationDestination(item: $picked) { ChatDetail(chatId: $0.id) }
    }

    func layout(_ ps: [Project], center: CGPoint, R: CGFloat) -> (project: [CGPoint], chats: [[CGPoint]]) {
        var proj: [CGPoint] = [], chats: [[CGPoint]] = []
        let n = max(ps.count, 1)
        for (i, p) in ps.enumerated() {
            let a = Double(i) / Double(n) * 2 * .pi - .pi / 2
            let pp = CGPoint(x: center.x + cos(a) * R, y: center.y + sin(a) * R)
            proj.append(pp)
            var row: [CGPoint] = []
            let m = p.chats.count
            for j in 0..<m {
                // Fan the chats outward, away from the Mac.
                let spread = 0.5
                let b = a + (m == 1 ? 0 : (Double(j) / Double(m - 1) - 0.5) * spread * Double(m))
                let r: CGFloat = 46
                row.append(CGPoint(x: pp.x + cos(b) * r, y: pp.y + sin(b) * r))
            }
            chats.append(row)
        }
        return (proj, chats)
    }

    var legend: some View {
        HStack(spacing: 14) {
            legendDot(.working, "Working \(store.working.count)")
            legendDot(.waiting, "Needs you \(store.approvals.count)")
            legendDot(.secondary, "Idle \(store.chats.filter { $0.state == "idle" }.count)")
        }
        .font(.caption).foregroundStyle(Color.ink2)
        .padding(.horizontal, 14).padding(.vertical, 8)
        .glassEffect(.regular, in: Capsule())
    }
    func legendDot(_ c: Color, _ t: String) -> some View {
        HStack(spacing: 5) { Circle().fill(c).frame(width: 7, height: 7); Text(t).contentTransition(.numericText()) }
    }
}

private func lerp(_ a: CGPoint, _ b: CGPoint, _ t: Double) -> CGPoint {
    CGPoint(x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t)
}
