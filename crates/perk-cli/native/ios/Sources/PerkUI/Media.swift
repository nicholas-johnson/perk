#if canImport(UIKit) && (PERK_PHOTO || PERK_PLAYBACK)
import PerkCore
import SwiftUI

#if PERK_PLAYBACK
import AVKit

struct PlaybackWidget: View {
    let w: ResolvedWidget
    @Environment(AppModel.self) private var app
    @Environment(\.scenePhase) private var scene
    @State private var player: AVPlayer?

    var body: some View {
        let url = URL(string: app.client.url(w.attr("src") ?? ""))
        VideoPlayer(player: player)
            .frame(height: Style(w).number("height") ?? (w.widget == "Audio" ? 96 : 240))
            .accessibilityLabel(w.attr("label") ?? w.widget)
            .modifier(Styled(style: Style(w)))
            .task(id: url) {
                release()
                if let url, ["http", "https"].contains(url.scheme?.lowercased()) {
                    player = AVPlayer(url: url)
                }
            }
            .onChange(of: scene) { _, phase in if phase != .active { player?.pause() } }
            .onDisappear(perform: release)
    }

    private func release() {
        player?.pause()
        player?.replaceCurrentItem(with: nil)
        player = nil
    }
}

#endif
#if PERK_PHOTO
import PhotosUI
import UniformTypeIdentifiers
#if PERK_CAMERA
import AVFoundation
#endif

/// The system photo picker grants access only to the selected image.
/// Camera permission is requested only after the capture button is pressed.
struct PhotoWidget: View {
    let w: ResolvedWidget
    @Environment(AppModel.self) private var app
    @Environment(ScreenSession.self) private var session
    @Environment(\.scenePhase) private var scene
    @State private var presenting = false
    @State private var upload = UploadState()
    @State private var work: Task<Void, Never>?
    @State private var reading: Progress?
    @State private var lifetime = NativeMount()

    private var limit: Int { min(16_777_216, max(1, Int(w.attr("maxBytes") ?? "") ?? 1_048_576)) }

    var body: some View {
        let mount = lifetime
        HStack {
            Button(w.attr("label") ?? "Choose photo") { present() }
            if upload.file != nil && upload.status == "failed" {
                Button("Retry") { upload.retry(); submit() }
            }
            if reading != nil || work != nil { ProgressView() }
        }
        .disabled(reading != nil || work != nil || session.posting)
        .modifier(Styled(style: Style(w)))
        .sheet(isPresented: $presenting, onDismiss: {
            if upload.status == "" && reading == nil { cancel() }
        }) {
            #if PERK_CAMERA
            if w.widget == "Camera" {
                CaptureCamera { image in
                    mount.deliver {
                        presenting = false
                        guard let image else { cancel(); return }
                        guard let data = image.jpegData(compressionQuality: 0.8) else { fail(); return }
                        pick(data, type: .jpeg)
                    }
                }.interactiveDismissDisabled()
            } else {
                library(mount)
            }
            #else
            library(mount)
            #endif
        }
        .onDisappear { dispose() }
        .onChange(of: scene) { _, phase in
            guard w.widget == "Camera", presenting || work != nil else { return }
            if phase == .background {
                dispose()
                cancel()
            }
            #if PERK_CAMERA
            if phase == .active, presenting, AVCaptureDevice.authorizationStatus(for: .video) != .authorized {
                dispose()
                fail()
            }
            #endif
        }
    }

    private func dispose() {
        lifetime.dispose()
        lifetime = NativeMount()
        work?.cancel()
        work = nil
        reading?.cancel()
        reading = nil
        presenting = false
        upload = UploadState()
    }

    private func present() {
        upload = UploadState()
        if w.widget == "Camera" {
            #if PERK_CAMERA
            guard UIImagePickerController.isSourceTypeAvailable(.camera) else { fail(); return }
            work = Task {
                let allowed = await AVCaptureDevice.requestAccess(for: .video)
                guard !Task.isCancelled else { return }
                work = nil
                if allowed && scene != .background { presenting = true } else { fail() }
            }
            #else
            fail()
            #endif
        } else { presenting = true }
    }

    private func library(_ mount: NativeMount) -> some View {
        SelectPhoto { provider in
            mount.deliver {
                presenting = false
                guard let provider else { cancel(); return }
                guard let type = provider.registeredContentTypes.first(where: { $0.conforms(to: .image) })
                else { fail(); return }
                let cap = limit
                // The temporary URL is valid only inside this callback.
                reading = provider.loadFileRepresentation(forTypeIdentifier: type.identifier) { url, _ in
                    let bytes = try? url.map { file -> Data in
                        let handle = try FileHandle(forReadingFrom: file)
                        defer { try? handle.close() }
                        var data = Data()
                        while data.count <= cap, let chunk = try handle.read(upToCount: min(65536, cap + 1 - data.count)), !chunk.isEmpty {
                            data.append(chunk)
                        }
                        return data
                    }
                    Task { @MainActor in
                        mount.deliver {
                            reading = nil
                            guard let bytes, !bytes.isEmpty else { fail(); return }
                            pick(bytes, type: type)
                        }
                    }
                }
            }
        }
    }

    private func cancel() { upload.cancel(); report() }
    private func fail() { upload.finish(success: false); report() }
    private func report() { session.send(id: w.id, event: "status", value: upload.status) }

    private func pick(_ bytes: Data, type: UTType) {
        let file = Upload(name: w.attr("name") ?? "file", filename: "photo." + (type.preferredFilenameExtension ?? "img"),
                          mime: type.preferredMIMEType ?? "application/octet-stream", data: bytes)
        upload.pick(file, maxBytes: limit)
        submit()
    }

    private func submit() {
        report()
        guard let file = upload.file, let action = w.attr("action") else { return }
        work = Task {
            let ok = await app.post(action: action, fields: w.fields ?? [], from: session, upload: file)
            guard !Task.isCancelled else { return }
            upload.finish(success: ok)
            work = nil
            report()
        }
    }
}

private struct SelectPhoto: UIViewControllerRepresentable {
    let selected: (NSItemProvider?) -> Void
    func makeCoordinator() -> Delegate { Delegate(selected) }
    func makeUIViewController(context: Context) -> PHPickerViewController {
        var config = PHPickerConfiguration()
        config.filter = .images
        config.selectionLimit = 1
        let picker = PHPickerViewController(configuration: config)
        picker.delegate = context.coordinator
        return picker
    }
    func updateUIViewController(_ controller: PHPickerViewController, context: Context) {}

    final class Delegate: PHPickerViewControllerDelegate {
        let selected: (NSItemProvider?) -> Void
        init(_ selected: @escaping (NSItemProvider?) -> Void) { self.selected = selected }
        func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
            selected(results.first?.itemProvider)
        }
    }
}

#if PERK_CAMERA
private struct CaptureCamera: UIViewControllerRepresentable {
    let selected: (UIImage?) -> Void
    func makeCoordinator() -> Delegate { Delegate(selected) }
    func makeUIViewController(context: Context) -> UIImagePickerController {
        let picker = UIImagePickerController()
        picker.sourceType = .camera
        picker.delegate = context.coordinator
        return picker
    }
    func updateUIViewController(_ controller: UIImagePickerController, context: Context) {}
    static func dismantleUIViewController(_ controller: UIImagePickerController, coordinator: Delegate) {
        controller.delegate = nil
    }

    final class Delegate: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
        let selected: (UIImage?) -> Void
        init(_ selected: @escaping (UIImage?) -> Void) { self.selected = selected }
        func imagePickerControllerDidCancel(_ picker: UIImagePickerController) { selected(nil) }
        func imagePickerController(_ picker: UIImagePickerController, didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) {
            selected(info[.originalImage] as? UIImage)
        }
    }
}
#endif
#endif
#endif
