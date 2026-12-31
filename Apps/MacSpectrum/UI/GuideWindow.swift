import AppKit
import SwiftUI

/// Help: the guides in docs/guides, shown in the app. (Its bundle has them in
/// Contents/Resources/guides; run from the source tree, they're read from there.)
struct GuideWindow: View {
    static let turn = Notification.Name("MacSpectrumGuideTurn")
    /// The page to show first: a file's name without .md.
    @MainActor static var wanted: String?
    @State private var page: String?
    @State private var history: [String] = []

    init() { _page = State(initialValue: Self.wanted ?? Guide.pages.first?.id) }

    var body: some View {
        NavigationSplitView {
            List(Guide.pages, selection: $page) { entry in
                Label(entry.title, systemImage: entry.symbol)
                    .tag(entry.id)
            }
            .navigationSplitViewColumnWidth(min: 190, ideal: 220)
        } detail: {
            if let page, let document = Guide.document(page) {
                ScrollViewReader { proxy in
                    ScrollView {
                        GuideDocumentView(blocks: document)
                            .padding(.horizontal, 32)
                            .padding(.vertical, 24)
                            .frame(maxWidth: 760, alignment: .leading)
                            .frame(maxWidth: .infinity)
                            .id("top")
                    }
                    .onChange(of: page) { proxy.scrollTo("top", anchor: .top) }
                }
                .environment(\.openURL, OpenURLAction { url in open(url) })
            } else {
                ContentUnavailableView("No guide", systemImage: "book.closed",
                                       description: Text("The guides weren’t found in the app."))
            }
        }
        .navigationTitle(Guide.pages.first { $0.id == page }?.title ?? "Guides")
        .toolbar {
            ToolbarItem(placement: .navigation) {
                Button("Back", systemImage: "chevron.backward") {
                    page = history.popLast()
                }
                .disabled(history.isEmpty)
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: Self.turn)) { _ in if let p = Self.wanted { page = p } }
        .onChange(of: page) { old, _ in
            if let old, history.last != old { history.append(old) }
        }
        .frame(minWidth: 720, minHeight: 520)
    }

    /// Links between guides stay in the window; the rest open in the
    /// browser.
    private func open(_ url: URL) -> OpenURLAction.Result {
        if url.scheme == nil || url.isFileURL {
            let name = (url.path as NSString).lastPathComponent
            let id = (name as NSString).deletingPathExtension
            if Guide.pages.contains(where: { $0.id == id }) {
                page = id
                return .handled
            }
        }
        return .systemAction
    }
}

private func inline(_ text: String) -> AttributedString {
    (try? AttributedString(markdown: text, options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace)))
        ?? AttributedString(text)
}

struct GuideDocumentView: View {
    let blocks: [GuideBlock]

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            ForEach(Array(blocks.enumerated()), id: \.offset) { _, block in
                view(block)
            }
        }
        .textSelection(.enabled)
    }

    @ViewBuilder
    private func view(_ block: GuideBlock) -> some View {
        switch block {
        case .heading(let level, let text):
            Text(inline(text))
                .font(level == 1 ? .largeTitle.weight(.semibold) : level == 2 ? .title2.weight(.semibold) : .title3.weight(.semibold))
                .padding(.top, level == 1 ? 0 : 10)
                .accessibilityAddTraits(.isHeader)
        case .paragraph(let text):
            Text(inline(text))
                .font(.body)
                .lineSpacing(3)
                .fixedSize(horizontal: false, vertical: true)
        case .bullets(let items):
            VStack(alignment: .leading, spacing: 6) {
                ForEach(Array(items.enumerated()), id: \.offset) { _, item in
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Text("•").foregroundStyle(.secondary)
                        Text(inline(item)).fixedSize(horizontal: false, vertical: true)
                    }
                }
            }
        case .numbered(let items):
            VStack(alignment: .leading, spacing: 6) {
                ForEach(Array(items.enumerated()), id: \.offset) { index, item in
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Text("\(index + 1).").monospacedDigit().foregroundStyle(.secondary)
                        Text(inline(item)).fixedSize(horizontal: false, vertical: true)
                    }
                }
            }
        case .code(let code):
            ScrollView(.horizontal, showsIndicators: false) {
                Text(code)
                    .font(.system(.callout, design: .monospaced))
                    .padding(12)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(.quaternary.opacity(0.6), in: RoundedRectangle(cornerRadius: 8))
        case .quote(let text):
            HStack(spacing: 10) {
                RoundedRectangle(cornerRadius: 2).fill(Color.accentColor).frame(width: 4)
                Text(inline(text))
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.vertical, 4)
            }
            .padding(10)
            .background(Color.accentColor.opacity(0.07), in: RoundedRectangle(cornerRadius: 8))
        case .table(let rows):
            Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 14, verticalSpacing: 8) {
                ForEach(Array(rows.enumerated()), id: \.offset) { index, row in
                    GridRow {
                        ForEach(Array(row.enumerated()), id: \.offset) { _, cell in
                            Text(inline(cell))
                                .font(index == 0 ? .callout.weight(.semibold) : .callout)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                    }
                    if index == 0 { Divider() }
                }
            }
            .padding(12)
            .background(.quaternary.opacity(0.35), in: RoundedRectangle(cornerRadius: 8))
        case .image(let url, let alt):
            if let image = NSImage(contentsOf: url) {
                Image(nsImage: image)
                    .resizable()
                    .aspectRatio(contentMode: .fit)
                    .frame(maxWidth: min(image.size.width, 640))
                    .clipShape(RoundedRectangle(cornerRadius: 8))
                    .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(.separator))
                    .accessibilityLabel(alt)
            }
        case .rule:
            Divider()
        }
    }
}

