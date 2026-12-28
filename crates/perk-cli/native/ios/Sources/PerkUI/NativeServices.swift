#if canImport(UIKit) || os(macOS)
import Foundation
import PerkCore
#if canImport(UIKit)
import UIKit
import UniformTypeIdentifiers
#endif

/// The generated decoder binds a typed input and typed event closures.
/// All callbacks, including disposal, run on the main actor.
@MainActor class NativeService<Input>: ServiceBinding {
    private(set) var app: AppModel!
    private(set) var session: ScreenSession!
    private(set) var input: Input!
    private(set) var foreground = false
    private(set) var disposed = false
    private var decode: ((ResolvedWidget, @escaping @MainActor (String, String) -> Void) -> Input?)!
    private var tasks: [String: Task<Void, Never>] = [:]
    #if canImport(UIKit)
    private var documentPicker: DocumentPicker?
    func pickDocument(_ types: [UTType], completion: @escaping (Result<URL, Error>) -> Void) {
        guard let host = session.presenter, documentPicker == nil else {
            completion(.failure(CancellationError()))
            return
        }
        let picker = DocumentPicker(types) { [weak self] result in
            guard let self, !disposed else { return }
            documentPicker = nil
            completion(result)
        }
        documentPicker = picker
        host.present(picker.controller, animated: true)
    }
    #endif

    final func bind(_ app: AppModel, _ session: ScreenSession,
                    _ decode: @escaping (ResolvedWidget, @escaping @MainActor (String, String) -> Void) -> Input?) -> Self {
        self.app = app
        self.session = session
        self.decode = decode
        return self
    }

    final func refresh(_ request: ResolvedWidget, active: Bool, emit: @escaping @MainActor (String, String) -> Void) {
        guard !disposed, let next = decode(request, emit) else { return }
        let old = input
        let wasActive = foreground
        input = next
        foreground = active
        update(old, wasActive: wasActive)
    }

    func update(_ old: Input?, wasActive: Bool) {}
    func dispatch(_ command: JSON) async -> JSON { .outcome("unavailable") }
    func dispose() {}

    final func task(_ name: String = "main", _ body: @escaping @MainActor () async -> Void) {
        tasks[name]?.cancel()
        tasks[name] = Task { @MainActor in
            guard !Task.isCancelled else { return }
            await body()
        }
    }

    final func close() {
        guard !disposed else { return }
        disposed = true
        tasks.values.forEach { $0.cancel() }
        tasks.removeAll()
        #if canImport(UIKit)
        documentPicker?.controller.dismiss(animated: false)
        documentPicker = nil
        #endif
        dispose()
    }
}

#if canImport(UIKit)
@MainActor extension ScreenSession {
    var presenter: UIViewController? {
        guard let scene = UIApplication.shared.connectedScenes.compactMap({ $0 as? UIWindowScene })
            .first(where: { $0.activationState == .foregroundActive }) else { return nil }
        var top = scene.keyWindow?.rootViewController
        while let next = top?.presentedViewController { top = next }
        return top
    }
}

@MainActor private final class DocumentPicker: NSObject, UIDocumentPickerDelegate {
    let controller: UIDocumentPickerViewController
    let completion: (Result<URL, Error>) -> Void
    init(_ types: [UTType], completion: @escaping (Result<URL, Error>) -> Void) {
        controller = UIDocumentPickerViewController(forOpeningContentTypes: types)
        self.completion = completion
        super.init()
        controller.delegate = self
    }
    func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
        completion(.failure(CancellationError()))
    }
    func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        guard let url = urls.first else { completion(.failure(CancellationError())); return }
        completion(.success(url))
    }
}
#endif
#endif
