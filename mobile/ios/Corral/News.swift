import SwiftUI

/// What's new in AI, read by your Mac: posts on X, new models and articles.
struct NewsView: View {
    @State private var news: API.News?
    @State private var error: String?
    @State private var kind = "all"
    @State private var query = ""
    @State private var loading = false

    private var shown: [API.NewsItem] {
        (news?.items ?? []).filter { (kind == "all" || $0.kind == kind) && (query.isEmpty || ($0.title + " " + $0.summary + " " + $0.source).localizedCaseInsensitiveContains(query)) }
            .sorted { $0.at > $1.at }
    }

    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 10) {
                Picker("Show", selection: $kind) {
                    Text("All").tag("all"); Text("Posts").tag("x"); Text("Models").tag("model"); Text("Articles").tag("post")
                }.pickerStyle(.segmented)
                if let error {
                    Text(error).font(.footnote).foregroundStyle(Color.warn).frame(maxWidth: .infinity, alignment: .leading)
                }
                if news == nil && error == nil {
                    HStack(spacing: 10) { ProgressView(); Text("Your Mac is reading the news…").foregroundStyle(Color.ink2) }
                        .frame(maxWidth: .infinity).padding(.vertical, 40)
                }
                ForEach(shown.prefix(150)) { row($0) }
                if news != nil && shown.isEmpty { Text("Nothing here yet.").foregroundStyle(Color.ink2).frame(maxWidth: .infinity).padding(.top, 40) }
            }
            .padding(.horizontal, 16).padding(.bottom, 24)
        }
        .background(BackdropView())
        .navigationTitle("AI news").navigationBarTitleDisplayMode(.inline)
        .searchable(text: $query, prompt: "Find")
        .refreshable { await load(fresh: true) }
        .task {
            #if DEBUG
            if ProcessInfo.processInfo.arguments.contains("-demo") { news = DesignDemo.news; return }
            #endif
            // Your Mac keeps a copy for half an hour, so looking again is cheap.
            while !Task.isCancelled { await load(fresh: false); try? await Task.sleep(for: .seconds(300)) }
        }
    }

    @ViewBuilder func row(_ i: API.NewsItem) -> some View {
        if let u = URL(string: i.url), ["http", "https"].contains(u.scheme?.lowercased() ?? "") {
            Link(destination: u) {
                VStack(alignment: .leading, spacing: 5) {
                    HStack(spacing: 6) {
                        Text(i.source).font(.caption.weight(.semibold)).foregroundStyle(i.kind == "model" ? Color.working : Color.accentC).lineLimit(1)
                        Spacer(minLength: 8)
                        Text(relative(i.at)).font(.caption).foregroundStyle(Color.ink2)
                    }
                    Text(i.title).font(i.kind == "x" ? .callout : .callout.weight(.semibold)).foregroundStyle(.primary).multilineTextAlignment(.leading)
                    if !i.summary.isEmpty && i.summary != i.title { Text(i.summary).font(.footnote).foregroundStyle(Color.ink2).lineLimit(4).multilineTextAlignment(.leading) }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(14)
                .card()
            }.buttonStyle(.plain)
        }
    }

    func load(fresh: Bool) async {
        guard !loading else { return }
        loading = true
        defer { loading = false }
        do { news = try await API.shared.news(fresh: fresh); error = nil }
        catch is CancellationError {}
        catch { if !Task.isCancelled { self.error = error.localizedDescription == "Not found." ? "Update Corral on your Mac to read the news here." : error.localizedDescription } }
    }
}
