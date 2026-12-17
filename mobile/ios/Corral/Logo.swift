import SwiftUI

/// Pixel marks for each agent, the same set the Mac app uses (src/Logo.tsx).
enum Logo {
    static let grids: [String: [String]] = [
        "claude": ["...........", "..#######..", "..#.###.#..", "###########", "###########", "..#######..", "..#.#.#.#..", "..#.#.#.#..", "..........."],
        "openai": ["..#####..", ".##...##.", "##..#..##", "#..###..#", "#.##.##.#", "#..###..#", "##..#..##", ".##...##.", "..#####.."],
        "gemini": ["....#....", "....#....", "...###...", "..#####..", "#########", "..#####..", "...###...", "....#....", "....#...."],
        "openrouter": [".........", ".#...#...", "..#...#..", "...#...#.", "....#...#", "...#...#.", "..#...#..", ".#...#...", "........."],
        "ollama": ["..#...#..", "..#...#..", ".#######.", "##.###.##", "#########", "####.####", ".#######.", ".#######.", "..##.##.."],
        "kimi": [".##...##.", ".##..##..", ".##.##...", ".####....", ".###.....", ".####....", ".##.##...", ".##..##..", ".##...##."],
        "copilot": [".........", "..#####..", ".#######.", "##.###.##", "##.###.##", "#########", "#.#####.#", "#.......#", ".#######."],
        "cursor": ["#........", "##.......", "###......", "####.....", "#####....", "######...", "###......", "#.##.....", "...##...."],
        "grok": ["#.......#", ".#.....#.", "..#...#..", "...#.#...", "....#....", "...#.#...", "..#...#..", ".#.....#.", "#.......#"],
        "opencode": ["#########", "#.......#", "#.#####.#", "#.#...#.#", "#.#...#.#", "#.#...#.#", "#.#####.#", "#.......#", "#########"],
        "qwen": ["....#....", "...###...", "..##.##..", ".##...##.", "##.....##", ".##...##.", "..##.##..", "...###...", "....#...."],
        "amp": [".....##..", "....##...", "...##....", "..######.", "....##...", "...##....", "..##.....", ".##......", ".#......."],
        "droid": ["...#.#...", "..#####..", ".#######.", ".##.#.##.", ".#######.", ".#.###.#.", ".#######.", "..#...#..", "..#...#.."],
        "goose": ["..#####..", ".##...##.", "##.......", "##.......", "##..####.", "##....##.", ".##...##.", "..#####..", "........."],
        "crush": [".........", ".##...##.", "####.####", "#########", "#########", ".#######.", "..#####..", "...###...", "....#...."],
        "aider": ["....#....", "...###...", "...#.#...", "..##.##..", "..#...#..", ".##...##.", ".#######.", "##.....##", "#.......#"],
        "deepseek": [".........", ".........", ".......#.", ".#####.##", "#########", "#.#######", "#########", ".#######.", "...#.#..."],
        "perplexity": ["#...#...#", ".#..#..#.", "..#####..", "###.#.###", "..#.#.#..", "..#####..", ".#..#..#.", "#...#...#", "........."],
        "mistral": ["#.......#", "##.....##", "###...###", "#.##.##.#", "#..###..#", "#...#...#", "#.......#", "#.......#", "#.......#"],
        "web": ["..#####..", ".#..#..#.", "#..###..#", "#########", "#..###..#", "#########", "#..###..#", ".#..#..#.", "..#####.."],
        "shell": [".........", "#........", ".#.......", "..#......", ".#.......", "#........", ".........", "...#####.", "........."],
    ]
    static let colors: [String: String] = [
        "claude": "#d97757",
        "openai": "#10a37f",
        "gemini": "#4f8df9",
        "openrouter": "#7b7ff7",
        "ollama": "#e7e7ea",
        "kimi": "#9aa7ff",
        "copilot": "#a371f7",
        "cursor": "#e7e7ea",
        "grok": "#e7e7ea",
        "opencode": "#cfcfd4",
        "qwen": "#7c5cff",
        "amp": "#f2b56b",
        "droid": "#f08a5d",
        "goose": "#d9d36c",
        "crush": "#e07a9a",
        "aider": "#5fd4a0",
        "deepseek": "#4d6bfe",
        "perplexity": "#20b8cd",
        "mistral": "#fa7a35",
        "web": "#6cc7d9",
        "shell": "#8a8a92",
    ]
    static let alias = ["codex": "openai", "chatgpt": "openai", "chat": "openrouter", "custom": "web"]
    static func key(agent: String, provider: String?) -> String {
        let id = (agent == "chat" || agent == "web") ? (provider ?? (agent == "chat" ? "openrouter" : "web")) : agent
        let k = alias[id] ?? id
        return grids[k] != nil ? k : "web"
    }
    static func color(_ key: String) -> Color { Color(hex: colors[key] ?? "#8a8a92") }
    static func name(agent: String) -> String {
        ["claude": "Claude Code", "codex": "Codex", "copilot": "Copilot", "gemini": "Gemini", "cursor": "Cursor", "grok": "Grok", "opencode": "OpenCode", "qwen": "Qwen", "amp": "Amp", "droid": "Droid", "goose": "Goose", "crush": "Crush", "aider": "Aider", "chat": "Model chat", "web": "Web"][agent] ?? agent.capitalized
    }
}

struct PixelLogo: View {
    let key: String
    var size: CGFloat = 16
    var tint: Color? = nil
    var body: some View {
        let grid = Logo.grids[key] ?? Logo.grids["web"]!
        let w = grid.map(\.count).max() ?? 9
        let side = max(w, grid.count)
        Canvas { ctx, sz in
            let px = sz.width / CGFloat(side)
            let ox = CGFloat(side - w) / 2, oy = CGFloat(side - grid.count) / 2
            for (y, row) in grid.enumerated() {
                for (x, ch) in row.enumerated() where ch == "#" {
                    ctx.fill(Path(CGRect(x: (CGFloat(x) + ox) * px, y: (CGFloat(y) + oy) * px, width: px + 0.3, height: px + 0.3)), with: .color(tint ?? Logo.color(key)))
                }
            }
        }
        .frame(width: size, height: size)
        .accessibilityLabel(key)
    }
}

/// A rounded badge with the agent logo on a tinted square, used for chats.
struct AgentBadge: View {
    let agent: String; var provider: String? = nil; var size: CGFloat = 34; var color: String? = nil
    var body: some View {
        let k = Logo.key(agent: agent, provider: provider)
        let c = color.map { Color(hex: $0) } ?? Logo.color(k)
        PixelLogo(key: k, size: size * 0.56, tint: c)
            .frame(width: size, height: size)
            .background(c.opacity(0.16), in: RoundedRectangle(cornerRadius: size * 0.28, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: size * 0.28, style: .continuous).stroke(c.opacity(0.35), lineWidth: 1))
    }
}
