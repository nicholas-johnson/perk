import Foundation
import CryptoKit

public struct ConfigError: Error, CustomStringConvertible {
    public let description: String

    public init(_ description: String) {
        self.description = description
    }
}

/// Every screen the app holds: `screens.json`, as the Perk compiler writes it.
public struct Manifest: Sendable {
    public let routes: [Route]
    /// One document for each route, in the same order.
    public let documents: [JSON]
    /// `404.native.perk`, when the app has one.
    public let notFound: JSON?

    public init(json: JSON) throws {
        guard json["v"]?.number == 1 || json["v"]?.number == Double(documentVersion) else {
            throw ConfigError("screens.json is for another version of the Perk runtime. Build the app again with `perk native`.")
        }
        var routes: [Route] = []
        var documents: [JSON] = []
        for screen in json["screens"]?.array ?? [] {
            guard let path = screen["path"]?.string, let document = screen["document"] else { continue }
            routes.append(Route(path: path, params: (screen["params"]?.array ?? []).compactMap(\.string), optional: (screen["optional"]?.array ?? []).compactMap(\.string)))
            documents.append(document)
        }
        self.routes = routes
        self.documents = documents
        if let notFound = json["not_found"], !notFound.isNull {
            self.notFound = notFound
        } else {
            self.notFound = nil
        }
    }
}

/// What `perk native` writes beside the screens: `perk.json`.
public struct AppConfig: Sendable {
    /// `https://example.com`, with no trailing slash.
    public let server: String
    /// The app's version, from `[native] version`.
    public let version: String
    /// `[server] login_path`. A `401` opens this screen.
    public let loginPath: String
    /// A debug build made by `perk native run`. It may talk to `localhost`
    /// over http, and it redraws when `perk dev` rebuilds.
    public let dev: Bool
    public let platform: Platform
    public private(set) var themes: [String: JSON] = [:]
    /// Set only when this app opts into an installation ID in perk.json.
    private(set) var installation: UUID?

    public init(server: String, version: String, loginPath: String = "/login", dev: Bool = false, platform: Platform = Platform()) throws {
        var server = server
        while server.hasSuffix("/") { server.removeLast() }
        if server.isEmpty {
            self.server = ""; self.version = version; self.loginPath = loginPath
            self.dev = false; self.platform = platform
            return
        }
        guard let parts = URLComponents(string: server), let scheme = parts.scheme?.lowercased(), let host = parts.host, !host.isEmpty else {
            throw ConfigError("`[native] server` in perk.toml is `\(server)`, which is not a URL. Write it as `https://example.com`.")
        }
        // A phone on a network it does not control must not send a session
        // token in the clear. Only a debug build may, and only to this machine.
        let local = ["localhost", "127.0.0.1", "::1"].contains(host.lowercased())
        guard scheme == "https" || (scheme == "http" && dev && local) else {
            throw ConfigError("`[native] server` in perk.toml is `\(server)`. A release build only talks to an `https://` server.")
        }
        self.server = server
        self.version = version
        self.loginPath = loginPath
        self.dev = dev
        self.platform = platform
    }

    /// Reads `perk.json`. With `allowDev` false, `dev` in the file is
    /// ignored: a release build is never a debug build, whatever the file
    /// says.
    public init(json: JSON, allowDev: Bool = true) throws {
        try self.init(json: json, allowDev: allowDev, installationRoot: nil)
    }

    init(json: JSON, allowDev: Bool = true, installationRoot: URL?) throws {
        let server = json["server"]?.string ?? ""
        guard !server.isEmpty || json["local"]?.bool == true else {
            throw ConfigError("perk.json has no `server`. Set `[native] server` in perk.toml and build the app again.")
        }
        try self.init(server: server, version: json["version"]?.string ?? "0.0.0", loginPath: json["login_path"]?.string ?? "/login", dev: allowDev && (json["dev"]?.bool ?? false), platform: Platform(json))
        themes = json["themes"]?.object ?? [:]
        if json["installation_id"]?.bool == true {
            let root = try installationRoot ?? FileManager.default.url(for: .applicationSupportDirectory,
                in: .userDomainMask, appropriateFor: nil, create: true)
            installation = try Installation.identifier(server: self.server, root: root)
        }
    }
}

/// A random ID scoped to this app container and server. Application Support
/// survives upgrades, and excluding the directory from backup prevents an ID
/// from moving to a restored installation. It is independent of the Keychain.
private enum Installation {
    private static let lock = NSLock()

    static func identifier(server: String, root: URL) throws -> UUID {
        try lock.withLock {
            var directory = root.appendingPathComponent("PerkInstallations", isDirectory: true)
            let files = FileManager.default
            try files.createDirectory(at: directory, withIntermediateDirectories: true,
                                      attributes: [.posixPermissions: 0o700])
            var attributes = URLResourceValues()
            attributes.isExcludedFromBackup = true
            try directory.setResourceValues(attributes)
            let key = SHA256.hash(data: Data(server.utf8)).map { String(format: "%02x", $0) }.joined()
            var file = directory.appendingPathComponent(key)
            if files.fileExists(atPath: file.path) {
                let raw = try String(contentsOf: file, encoding: .utf8)
                if let id = UUID(uuidString: raw), id.uuid.6 >> 4 == 4, id.uuid.8 >> 6 == 2 {
                    return id
                }
            }
            let id = UUID()
            try Data(id.uuidString.utf8).write(to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
            try files.setAttributes([.posixPermissions: 0o600], ofItemAtPath: file.path)
            try file.setResourceValues(attributes)
            return id
        }
    }
}
