// Compile with the tagged PerkCore sources, never the candidate client.
import Foundation

@main
struct Compatibility {
    @MainActor
    static func main() async throws {
        let args = CommandLine.arguments
        let store = URL(fileURLWithPath: "client-session")
        let saved = args[2] == "login" ? nil : try String(contentsOf: store, encoding: .utf8)
        let tokens = MemoryTokenStore(token: saved)
        let client = Client(server: args[1], version: "1.0.0", tokens: tokens)
        let action = args[2]
        if action == "login" {
            let result = try await client.post(action: "/login", fields: [Field("user", "alice")]).get()
            guard result.redirect == "/account", let token = tokens.token, !token.isEmpty else {
                fatalError("Login did not establish a session")
            }
            try token.write(to: store, atomically: true, encoding: .utf8)
        }
        let data = await client.data(path: "/account", query: [])
        switch action {
        case "reject":
            guard case .failure(.updateRequired(let message)) = data, !message.isEmpty,
                  tokens.token != nil else { fatalError("Expected a mandatory update") }
            let write = await client.post(action: "/logout", fields: [])
            guard case .failure(.updateRequired) = write else { fatalError("Old write accepted") }
        case "revoked":
            guard case .failure(.unauthorized) = data, tokens.token == nil else {
                fatalError("Rollback restored a revoked token")
            }
        default:
            guard try data.get()["account"]?["displayName"]?.string == "Alice Liddell" else {
                fatalError("The installed screen lost a field")
            }
            if action == "logout" {
                _ = try await client.post(action: "/logout", fields: []).get()
                guard tokens.token == nil else { fatalError("Logout retained the token") }
                // Keep the original on disk to replay it against the rollback.
            }
        }
    }
}
