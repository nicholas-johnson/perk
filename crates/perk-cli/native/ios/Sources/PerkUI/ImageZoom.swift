import ImageIO
import PerkCore
import SwiftUI

/// Pinch, pan and load handling for `<Image zoom>`. Display images stay still.
struct ZoomImage: View {
    let w: ResolvedWidget
    @Environment(AppModel.self) private var app
    @Environment(ScreenSession.self) private var session
    @State private var image: Image?
    @State private var failed = false
    @State private var loading = true

    private var src: String { w.attr("src") ?? "" }
    private var fallback: String { w.attr("fallback") ?? "" }
    private var attempt: String { w.attr("attempt") ?? "0" }
    private var bound: CGFloat {
        CGFloat(Double(w.attr("scale") ?? "1") ?? 1)
    }

    var body: some View {
        let style = Style(w)
        let alt = w.attr("alt") ?? ""
        Group {
            if loading {
                ProgressView().tint(.white)
            } else if failed || image == nil {
                Color.clear
            } else if let image {
                ZoomCanvas(image: image, alt: alt, scale: bound) { next in
                    if w.handles("input") { session.send(id: w.id, event: "input", value: String(Double(next))) }
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .modifier(Styled(style: style, growsByDefault: true))
        .task(id: "\(src)/\(fallback)/\(attempt)") { await load() }
        .accessibilityHidden(alt.isEmpty)
        .accessibilityLabel(alt)
    }

    private func load() async {
        loading = true
        failed = false
        image = nil
        if src.isEmpty {
            loading = false
            failed = true
            if w.handles("error") { session.send(id: w.id, event: "error") }
            return
        }
        if let loaded = await fetch(src) {
            image = loaded
            loading = false
            return
        }
        if !fallback.isEmpty && fallback != src, let loaded = await fetch(fallback) {
            image = loaded
            loading = false
            if w.handles("fallback") { session.send(id: w.id, event: "fallback") }
            return
        }
        loading = false
        failed = true
        if w.handles("error") { session.send(id: w.id, event: "error") }
    }

    private func fetch(_ href: String) async -> Image? {
        guard let url = URL(string: app.client.url(href)) else { return nil }
        do {
            let (data, response) = try await URLSession.shared.data(from: url)
            guard (response as? HTTPURLResponse)?.statusCode == 200,
                  let source = CGImageSourceCreateWithData(data as CFData, nil),
                  let bitmap = CGImageSourceCreateImageAtIndex(source, 0, nil) else { return nil }
            return Image(decorative: bitmap, scale: 1)
        } catch {
            return nil
        }
    }
}

private struct ZoomCanvas: View {
    let image: Image
    let alt: String
    let scale: CGFloat
    let onScale: (CGFloat) -> Void
    @State private var zoom: CGFloat = 1
    @State private var origin = CGSize.zero
    @State private var fitted = CGSize.zero
    @GestureState private var pinch: CGFloat = 1
    @GestureState private var pan = CGSize.zero

    private func clamp(_ value: CGFloat) -> CGFloat { min(5, max(1, value)) }

    private func bounded(_ delta: CGSize, _ factor: CGFloat, _ box: CGSize) -> CGSize {
        let x = max(0, (fitted.width * factor - box.width) / 2)
        let y = max(0, (fitted.height * factor - box.height) / 2)
        return CGSize(width: min(x, max(-x, origin.width + delta.width)),
                      height: min(y, max(-y, origin.height + delta.height)))
    }

    private func apply(_ next: CGFloat, resetOrigin: Bool) {
        zoom = clamp(next)
        if resetOrigin || zoom == 1 { origin = .zero }
        onScale(zoom)
    }

    var body: some View {
        GeometryReader { area in
            let factor = clamp(zoom * pinch)
            image.resizable().scaledToFit()
                .onGeometryChange(for: CGSize.self) { $0.size } action: { fitted = $0 }
                .scaleEffect(factor)
                .offset(bounded(pan, factor, area.size))
                .frame(width: area.size.width, height: area.size.height)
                .clipped().contentShape(Rectangle())
                .accessibilityLabel(alt)
                .onTapGesture(count: 2) { apply(zoom > 1 ? 1 : 2.5, resetOrigin: true) }
                .gesture(MagnifyGesture().updating($pinch) { value, state, _ in state = value.magnification }
                    .onEnded { value in
                        apply(zoom * value.magnification, resetOrigin: false)
                        origin = bounded(.zero, zoom, area.size)
                    })
                .simultaneousGesture(DragGesture().updating($pan) { value, state, _ in state = value.translation }
                    .onEnded { origin = bounded($0.translation, zoom, area.size) })
                .onChange(of: area.size) { _, _ in apply(1, resetOrigin: true) }
        }
        .onAppear { zoom = clamp(scale) }
        .onChange(of: scale) { _, next in
            let value = clamp(next)
            if value != zoom {
                zoom = value
                if value == 1 { origin = .zero }
            }
        }
    }
}
