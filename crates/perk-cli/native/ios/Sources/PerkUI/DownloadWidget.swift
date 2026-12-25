#if canImport(UIKit) && PERK_DOWNLOAD
import SwiftUI
import PerkCore

struct DownloadWidget: View {
    let w: ResolvedWidget
    @Environment(AppModel.self) private var app
    @Environment(ScreenSession.self) private var session
    @Environment(\.scenePhase) private var scene
    @State private var work: Task<Void, Never>?
    @State private var status = "idle"
    @State private var fraction = 0.0
    @State private var photo: UIImage?
    @State private var preview: String?

    private var store: DownloadStore { app.client.downloads }
    private var src: String { w.attr("src") ?? "" }
    private var label: String { w.attr("label") ?? "Download" }
    private var limit: Int { Int(w.attr("maxBytes") ?? "") ?? 67_108_864 }

    var body: some View {
        VStack(alignment: .leading) {
            Text(label)
            if status == "downloading" { ProgressView(value: fraction) }
            HStack {
                if work != nil {
                    Button("Pause") { stop() }
                } else if status == "ready" {
                    Button("Open") {
                        do {
                            photo = try store.imageData(src,limit:limit).flatMap{UIImage(data:$0)}
                            preview = photo == nil ? try store.preview(src, limit: limit) : ""
                        }
                        catch { report("failed") }
                    }
                } else {
                    Button(status == "paused" ? "Resume" : status == "failed" ? "Retry" : "Download") { start() }
                }
                if work == nil && status != "idle" {
                    Button("Delete", role: .destructive) {
                        do {
                            try store.remove(src)
                            update(0)
                            report("idle")
                        } catch { report("failed") }
                    }
                }
            }.buttonStyle(.bordered)
            if status == "failed" { Text("Download unavailable") }
        }
        .modifier(Styled(style: Style(w)))
        .sheet(isPresented: Binding(get: { preview != nil }, set: { if !$0 { preview = nil } })) {
            NavigationStack {
                ScrollView {
                    if let photo {Image(uiImage:photo).resizable().scaledToFit()}
                    else {Text(verbatim: preview ?? "").padding()}
                }
                    .navigationTitle(label)
                    .toolbar { Button("Close") { preview = nil } }
            }.privacySensitive()
        }
        .onChange(of:src) { _, _ in stop(); photo=nil;preview=nil;report(store.status(src,limit:limit)) }
        .onAppear { report(store.status(src, limit: limit)) }
        .onDisappear { photo=nil; preview = nil; stop() }
        .onChange(of: scene) { _, phase in
            if phase == .background { photo=nil; preview = nil; stop() }
        }
    }

    private func update(_ value: Double) {
        fraction = value
        session.send(id: w.id, event: "progress", value: String(value))
    }

    private func report(_ state: String) {
        status = state
        session.send(id: w.id, event: "status", value: state)
    }

    private func stop() {
        guard let work else { return }
        work.cancel()
        self.work = nil
        report(store.status(src, limit: limit))
    }

    private func start() {
        report("downloading")
        work = Task {
            defer { if !Task.isCancelled { work = nil } }
            do {
                try await store.download(src, limit: limit, progress: update)
                if !Task.isCancelled { report("ready") }
            } catch {
                guard !Task.isCancelled else { return }
                if let failure = error as? Failure { _ = app.handle(failure, from: session) }
                report(store.status(src, limit: limit) == "paused" ? "paused" : "failed")
            }
        }
    }
}
#endif
