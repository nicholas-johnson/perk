# Native navigation, links and notifications

[Native apps](native-apps.md) · [Native screens](../site/src/routes/docs/native-screens.md)

Choose capabilities in the application's `perk.toml`. Each group is optional. Rebuild the phone app after changing these settings. The CLI writes public runtime settings to `perk.json` and updates the platform projects on each build.

```toml
[native]
id = "com.example.library"
server = "https://api.example.com"
tabs = [{ label = "Home", path = "/" }, { label = "Saved", path = "/saved" }]
link_hosts = ["example.com", "www.example.com"]
auth_start = "/sign-in/start"
auth_callback = "https://login.example.com/return"
auth_finish = "/sign-in/exchange"
push_action = "/devices"
```

## Installation identifiers

Set `installation_id = true` under `[native]` only if your service needs to recognise a particular app installation across sign-ins. Both platforms generate a random UUIDv4 for the configured server and persist it in app-private storage excluded from backups. A reinstall or a different server gets a different identifier. The default is off.

The native client sends `Perk-Installation` to its own Rust server. Read it through `ctx.installation_id()`. Missing, malformed, duplicate and non-native values yield `None`. Use it for correlation only. Anyone can supply headers, so always authenticate the account and check permissions separately. Keep the value out of URLs, logs and response projections.

## Tabs

Declare two to five labelled tabs with distinct local paths. Provide a native screen for each path. The first tab opens on launch. Each tab retains its own navigation stack while switching tabs in the running app. Omit `tabs` for a single stack starting at `/`.

## Verified links

Each entry in `link_hosts` is an exact lowercase DNS host. Declare each subdomain separately. The CLI adds associated domains to the generated iOS entitlements and separate HTTPS auto-verification filters to the Android manifest. A content link such as `https://example.com/item/42` can open an installed native screen. A web-only destination opens in the browser. The app server must still authorise each request.

**Domain owners must publish the association files.** Use the real application identifier and signing certificate for the build being tested.

- Serve `/.well-known/apple-app-site-association` on every associated host. List the signed app identifier and the paths the app should handle.
- Serve `/.well-known/assetlinks.json` on every associated host. Associate the Android application ID and the SHA-256 fingerprint of the certificate that signs the installed build.
- Include the dedicated callback host in both deployments, restricting the Apple association there to the callback path. Keep the callback host out of `link_hosts`.

The allowlist rejects ambiguous links, including explicit ports, credentials in the authority, empty paths, network paths, dot segments and encoded path separators. The app classifies the raw URL before navigating. Incoming links and push taps confer no permissions.

### Selecting a site

Listing two or more distinct hosts in `link_hosts` enables site selection. A verified link that opens a native screen selects its host. A web-only link opens in the browser and leaves the selection unchanged. A screen can also offer a site picker with buttons such as `<Button href="perk:host/www.example.com">Main site</Button>`. Only exact hosts on the list are accepted.

The app remembers the last choice on this device for the configured server. Until a site is selected, requests use the server default. After selection, native API requests to that same server include `Perk-Link-Host`. Apps with fewer than two hosts omit the header. Validate the host again on the server, authorise the requested content independently and vary any shared response cache by site. This header grants no access.

A site change checks the current screen's leave guard, clears all tab stacks and returns to the first tab. A deep link then opens its target there. Each site has its own preferences and retryable saves. An in-flight action or pending non-retryable save can delay a switch. Retry it once the save finishes.

## Browser sign-in

Set all three `auth_*` keys together. The start and finish paths belong to the app's Rust server. Use a separate HTTPS callback host, with an exact path and no configured query or fragment. Start authentication with an explicit native button.

```svelte
<Button href="/sign-in/start">Sign in</Button>
```

1. The app starts a system browser flow with a fresh `state` and a `challenge` derived from a private verifier. Use an HTTPS server for this flow. The iOS HTTPS authentication session requires iOS 17.4 or later.
2. Bind the challenge and state to a short-lived transaction on the server. After authentication redirect to the exact callback with only `code` and `state` query parameters. Use a single-use code suitable for a URL.
3. The app checks the active flow and state, then posts `code`, `state` and `verifier` to `auth_finish`. Verify that base64url-encoded SHA-256 of the verifier, without padding, matches the challenge. Atomically consume the transaction and issue the normal app session. Return a validated local destination through the native action response.

Keep upstream access and refresh tokens on the server. Reject expired, mismatched and replayed exchanges. A notification or a content link cannot complete a pending sign-in.

## Opt-in notifications

Set `push_action` to a local registration endpoint and present an explicit permission control.

```svelte
<Button href="perk:notifications">Enable notifications</Button>
```

- On iOS enable push notifications for the app identifier. The generated project installs an APNs delegate and sets the development entitlement for `perk native run ios` or production for `perk native build ios`.
- On Android put the public Android client configuration in `android/google-services.json` under the app crate. The generator selects the client matching the application ID and emits four resource values for Firebase Messaging. It enables the messaging service and notification permission and disables automatic registration by default. Removing `push_action` removes the generated service, dependency and resources on regeneration.

The runtime posts form fields `platform` (`ios` or `android`), `event` (`token`, `denied` or `failed`) and `token` (empty for failures or denial). Return a 2xx response. Treat registrations as replaceable, revoke subscriptions on logout and check authorisation before sending. Keep provider credentials and signing keys outside the app bundle. The application decides who receives a notification.

Include an absolute HTTPS `url` on an allowed content host in the APNs custom payload or Android data message. On Android include `title` and optionally `body` in the data message. Use the same link checks for a notification tap as for a content link. Avoid sensitive text in notifications.

## Verification

Run `cargo test --locked -p perk-config -p perk-native-spec -p perk-cli`. The shared [delivery vectors](../crates/perk-cli/native/vectors/delivery.json) exercise host and callback classification. Generation tests check that opting out removes stale manifests, resources and entitlements.

On each signed device, check cold and warm launches through a real associated domain, native and browser destinations, an unrelated host, a cancelled login, a stale callback and a second exchange with the same code. Switch tabs after opening a detail screen and test Back. Deny notification permission before testing grant, token rotation, logout and a cold launch from a tap. These checks require the application's domain associations, signing identities and delivery infrastructure.
