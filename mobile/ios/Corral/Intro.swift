import SwiftUI

/// The opening animation, the same idea as the Mac app's (src/Intro.tsx), tuned for a phone:
/// fence posts rise in a ring, the rail draws round them, agents wander into the pen,
/// then the wordmark. About 2.6 s; a tap skips it; off with Reduce Motion.
struct IntroView: View {
    var onDone: () -> Void
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var posts = false
    @State private var rail: CGFloat = 0
    @State private var herd = false
    @State private var word = false
    @State private var leaving = false

    private let agents = ["claude", "openai", "gemini", "copilot", "deepseek", "qwen", "mistral"]
    private let postCount = 14
    private let r: CGFloat = 104

    var body: some View {
        ZStack {
            Color.bg.ignoresSafeArea()
            RadialGradient(colors: [Color.accentC.opacity(0.14), .clear], center: .center, startRadius: 0, endRadius: 260)
                .ignoresSafeArea()
                .opacity(posts ? 1 : 0)

            VStack(spacing: 34) {
                ZStack {
                    ForEach(0..<postCount, id: \.self) { i in
                        let a = Double(i) / Double(postCount) * 2 * .pi
                        Capsule()
                            .fill(Color.white.opacity(0.85))
                            .frame(width: 4, height: 16)
                            .scaleEffect(y: posts ? 1 : 0, anchor: .bottom)
                            .opacity(posts ? 1 : 0)
                            .rotationEffect(.radians(a + .pi / 2))
                            .offset(x: cos(a) * r, y: sin(a) * r)
                            .animation(.spring(response: 0.45, dampingFraction: 0.7).delay(Double(i) * 0.03), value: posts)
                    }
                    Circle()
                        .trim(from: 0, to: rail * 0.83)
                        .stroke(LinearGradient(colors: [Color(hex: "#f4f5f8"), Color(hex: "#a9abb6")], startPoint: .top, endPoint: .bottom),
                                style: StrokeStyle(lineWidth: 6, lineCap: .round))
                        .rotationEffect(.degrees(-58))
                        .frame(width: r * 2 + 22, height: r * 2 + 22)
                    ForEach(Array(agents.enumerated()), id: \.offset) { i, id in
                        let settle = Double(i) / Double(agents.count) * 2 * .pi
                        let rr: CGFloat = i == 0 ? 0 : 40 + CGFloat(i % 2) * 14
                        let from = Double.pi * 0.25 + Double(i) * 0.35 - 1.0
                        let k = Logo.key(agent: id, provider: nil)
                        PixelLogo(key: k, size: 22)
                            .shadow(color: Logo.color(k).opacity(0.6), radius: herd ? 6 : 0)
                            .offset(x: herd ? cos(settle) * rr : cos(from) * 330,
                                    y: herd ? sin(settle) * rr : sin(from) * 330)
                            .opacity(herd ? 1 : 0)
                            .animation(.spring(response: 0.7, dampingFraction: 0.78).delay(Double(i) * 0.06), value: herd)
                    }
                }
                .frame(width: 260, height: 260)

                VStack(spacing: 6) {
                    Text("Corral").font(.system(size: 34, weight: .semibold, design: .rounded))
                    Text("All your agents, kept together").font(.subheadline).foregroundStyle(.secondary)
                }
                .opacity(word ? 1 : 0)
                .offset(y: word ? 0 : 10)
            }
        }
        .opacity(leaving ? 0 : 1)
        .blur(radius: leaving ? 10 : 0)
        .scaleEffect(leaving ? 1.04 : 1)
        .contentShape(Rectangle())
        .onTapGesture { finish() }
        .task { await run() }
    }

    private func run() async {
        if reduceMotion { onDone(); return }
        posts = true
        try? await Task.sleep(for: .milliseconds(350))
        withAnimation(.easeInOut(duration: 0.75)) { rail = 1 }
        try? await Task.sleep(for: .milliseconds(500))
        herd = true
        try? await Task.sleep(for: .milliseconds(750))
        withAnimation(.easeOut(duration: 0.45)) { word = true }
        try? await Task.sleep(for: .milliseconds(900))
        finish()
    }

    private func finish() {
        guard !leaving else { return }
        withAnimation(.easeInOut(duration: 0.45)) { leaving = true }
        Task {
            try? await Task.sleep(for: .milliseconds(450))
            onDone()
        }
    }
}
