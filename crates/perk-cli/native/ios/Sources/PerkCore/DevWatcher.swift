import Foundation

/// Redraws a debug app when `perk dev` rebuilds.
///
/// The dev server holds an event stream open at `/_perk/dev/events` and
/// names its build in the first frame. A rebuild restarts the server, the
/// stream ends, and the next one names a new build. The watcher then reads
/// the new screens from `/_perk/dev/native/screens.json`.
///
/// A release build never runs this, and a production server has neither URL.
@MainActor
public final class DevWatcher {
    private let app: AppModel
    private let session: URLSession

    public init(app: AppModel) {
        self.app = app
        let config = URLSessionConfiguration.ephemeral
        config.httpCookieStorage = nil
        config.requestCachePolicy = .reloadIgnoringLocalCacheData
        // The stream is quiet between builds.
        config.timeoutIntervalForRequest = 3600
        session = URLSession(configuration: config)
    }

    /// Runs until its task is cancelled.
    public func run() async {
        // The app may have been built before the last change to a screen.
        await loadScreens()
        var seen: String?
        while !Task.isCancelled {
            if let url = URL(string: app.config.server + "/_perk/dev/events") {
                do {
                    let (bytes, _) = try await session.bytes(from: url)
                    var event = ""
                    for try await line in bytes.lines {
                        if let name = field(line, "event") {
                            event = name
                        } else if let data = field(line, "data"), event == "build" {
                            if let seen, seen != data {
                                await loadScreens()
                            }
                            seen = data
                        }
                    }
                } catch {
                    // The server is restarting. Try again shortly.
                }
            }
            try? await Task.sleep(nanoseconds: 400_000_000)
        }
    }

    private func field(_ line: String, _ name: String) -> String? {
        guard line.hasPrefix(name + ":") else { return nil }
        return line.dropFirst(name.count + 1).trimmingCharacters(in: .whitespaces)
    }

    private func loadScreens() async {
        guard let url = URL(string: app.config.server + "/_perk/dev/native/screens.json") else { return }
        guard let (data, response) = try? await session.data(from: url), (response as? HTTPURLResponse)?.statusCode == 200 else { return }
        guard let json = try? JSON.parse(data), let manifest = try? Manifest(json: json) else { return }
        app.install(manifest)
    }
}
