---
title: Ship a phone app
description: Give a Perk app two phone screens, run them in the iPhone simulator and the Android emulator with perk native, and build the signed files the App Store and Google Play take.
order: 11
level: Intermediate
duration: 40 min
---

## What you'll build

A phone app called Greeter, for iOS and for Android, from one Perk project:

- a counter screen that keeps its `$state` on the phone;
- a screen that reads a greeting from a Rust resolver as you type, and signs a guest book with a Rust action;
- a debug app that redraws when you save a screen;
- a signed `.aab` for Google Play and a signed `.ipa` for the App Store.

The screens are `.native.perk` files next to the web pages. Each widget in them is a SwiftUI view on iOS and a Jetpack Compose view on Android. Nothing is drawn in a web view, and you write no Swift or Kotlin.

The server is the same Perk app. The phone calls the resolvers and actions the web pages already use.

## Prerequisites

- The `perk` command. See [CLI](/docs/cli/#installing).
- For iOS: a Mac with Xcode 15 or newer.
- For Android: Android Studio, which brings the JDK, the Android SDK and an emulator. It runs on macOS, Linux and Windows.
- To release: an Apple Developer account for the App Store, and a Google Play Console account for Google Play. Steps 1 to 6 need neither.

One platform is enough to follow along. Skip the commands for the other.

[Data from the server](/tutorials/server-data/) and [Editing a profile](/tutorials/profile-form/) explain resolvers and actions in more depth than this tutorial does.

## Step 1: Check your machine

```bash
perk native doctor
```

```text
iOS
     ok Xcode 16.4
     ok an iPhone simulator (iPhone 16, iOS 18.6)

Android
     ok Java 21 (/Applications/Android Studio.app/Contents/jbr/Contents/Home)
     ok the Android SDK (/Users/you/Library/Android/sdk)
     ok the Android 16 platform (android-36)
     ok adb
     ok an emulator (Medium_Phone_API_36.1)

Ready for `perk native run ios` and `perk native run android`.
```

A line that is not `ok` says what is missing and how to get it. An Android emulator is made in Android Studio, under Device Manager.

## Step 2: Create the project

```bash
perk new greeter
cd greeter
```

`perk new` writes a web app with three pages: `/`, `/counter` and `/hello`. It has no phone screens yet:

```bash
perk routes
```

```text
route     clients  mode      JS bytes CSS bytes
/counter  web      request      14162       563
/hello    web      request          0       432
/         web      static           0       595
```

## Step 3: Write the first screen

A phone app opens at `/`, so it needs a screen there. Create `src/routes/index.native.perk`, beside `index.perk`:

```perk partial title=src/routes/index.native.perk
<script>
  let count = $state(0);
</script>

<Screen title="Greeter">
  <Text class="count">{count}</Text>
  <Row class="buttons">
    <Button onclick={() => count -= 1} disabled={count <= 0} label="One less">−</Button>
    <Button onclick={() => count += 1} label="One more">+</Button>
  </Row>
</Screen>

<style>
  Screen { padding: 24; gap: 16; align: center; }
  Row.buttons { gap: 16; }
  Text.count { role: title; }
</style>
```

Three things differ from a web page:

- **The tags are widgets.** There are nine: `Screen`, `Stack`, `Row`, `Text`, `Image`, `List`, `Scroll`, `Button` and `TextField`. HTML tags are an error here.
- **A handler is one assignment.** `count += 1` runs on the phone, which has no JavaScript engine. Anything more than an assignment to `$state` is a compile error.
- **`<style>` is not CSS.** Sizes are plain numbers, and `role: title` asks for the platform's own title text. `label` is what a screen reader says for a button that shows only a symbol.

The file name gives the screen the same path as `index.perk`. `perk routes` now shows both clients on `/`:

```text
/         web, native  static           0       595
```

## Step 4: Run it

On a Mac:

```bash
perk native run ios
```

On any machine with Android Studio:

```bash
perk native run android
```

The first run takes a few minutes, most of it Xcode or Gradle fetching and compiling what the app is built on. Later runs take well under a minute. The command starts a simulator or emulator when none is open, installs the app and opens it:

```text
perk native: building the iOS app for iPhone 16 (iOS 18.6)
perk native: `Greeter` is open in iPhone 16
```

Then it runs [`perk dev`](/docs/cli/#perk-dev) and keeps running. Press **+** in the app and the number goes up.

You have no Xcode project and no Gradle project to look after. Each run writes one under `target/perk-native/greeter/`, from templates inside the `perk` command, and puts your screens in it.

To have both phones open at once, run the second command in another terminal. It finds the server already running and returns when its app is open.

## Step 5: Change a screen while it runs

Leave the app open. In `index.native.perk`, change the title:

```perk partial
<Screen title="Greeter counter">
```

Save. A few seconds later the title changes in the app, on both phones, without a reinstall. A debug app asks `perk dev` for its screens and listens for changes. A released app carries its screens inside it.

A mistake shows in the terminal the same way a web page's does. Try `<Button onclick={() => alert(count)}>`, read the error, then take it out.

Set the title back to `Greeter` before you go on.

## Step 6: Read from Rust and write to Rust

`perk new` wrote a resolver called `greeting` in `src/sources.rs`. The web page at `/hello` reads it. The phone will read the same one, and add a guest book.

First the server side. Add a second source to the end of `src/sources.rs`:

```rust title=src/sources.rs
#[derive(Serialize)]
pub struct GuestsView {
    pub names: Vec<String>,
    pub count_label: String,
}

pub async fn guests(ctx: &Ctx) -> Result<GuestsView, Error> {
    let names = ctx.guests.lock().unwrap().clone();
    let count_label = match names.len() {
        0 => "Nobody has signed yet.".into(),
        1 => "1 signature".into(),
        n => format!("{n} signatures"),
    };
    Ok(GuestsView { names, count_label })
}
```

The label is made in Rust on purpose. Both phones and the web page then show the same words, and no screen has to work out a plural.

Create `src/actions.rs`:

```rust title=src/actions.rs
use perk::{Error, Form, Redirect};

type Ctx = perk::RequestContext<crate::AppState>;

pub async fn sign(ctx: Ctx, form: Form) -> Result<Redirect, Error> {
    let name = form.get("name").unwrap_or("").trim();
    if name.is_empty() || name.chars().count() > 40 {
        return Err(Error::BadRequest("Type a name of 1 to 40 characters.".into()));
    }
    ctx.guests.lock().unwrap().push(name.to_owned());
    Ok(Redirect::to("/hello"))
}
```

Then give the app the list and the action. Replace `src/lib.rs`:

```rust title=src/lib.rs
//! greeter: a Perk application.

pub mod actions;
pub mod sources;

/// The routes `build.rs` compiled from `src/routes/**/*.perk`.
pub mod generated {
    include!(concat!(env!("OUT_DIR"), "/perk_generated.rs"));
}

pub struct AppState {
    pub app_name: String,
    pub guests: std::sync::Mutex<Vec<String>>,
}

pub fn app(secure_cookies: bool) -> perk::App<AppState> {
    let state = AppState { app_name: "greeter".into(), guests: Default::default() };
    perk::App::new(generated::manifest(), state)
        .secure_cookies(secure_cookies)
        .action("/sign", actions::sign)
}
```

Now the screen. Create `src/routes/hello.native.perk`:

```perk partial title=src/routes/hello.native.perk
<script>
  import { greeting, guests } from "$sources";
  let name = $state("");
</script>

<Screen title="Hello">
  <TextField value={name} oninput={(text) => name = text} placeholder="Your name" label="Your name" />
  <DataSource source={greeting} load="client" args={{ name }} let:data>
    <Text class="message">{data.message}</Text>
  </DataSource>
  <Button class="sign" action="/sign" fields={{ name }} disabled={name === ""}>Sign the guest book</Button>
  <DataSource source={guests} load="server" let:data>
    <Text class="count">{data.countLabel}</Text>
    <List>
      {#each data.names as guest}
        <Text>{guest}</Text>
      {/each}
    </List>
  </DataSource>
</Screen>

<style>
  Screen { padding: 24; gap: 16; }
  Text.message { role: heading; }
  Text.count { role: caption; color: secondary; }
  Button.sign { background: accent; }
</style>
```

And a way to get there. In `index.native.perk`, add a button under the `<Row>`, and a rule for it:

```perk partial title=src/routes/index.native.perk
  <Button class="go" href="/hello">Say hello</Button>
```

```perk partial
  Button.go { background: accent; }
```

Save everything. `perk dev` rebuilds the server, and the app redraws. Press **Say hello**:

- The new screen slides in with the platform's back button. `href` to a path that has a screen pushes that screen.
- `guests` is `load="server"`: the app fetches it before the screen shows, and the screen says "Nobody has signed yet."
- Type a name. `greeting` is `load="client"` with `args={{ name }}`, so it loads again when `name` changes, and the heading becomes "Hello, Ada, from a Rust resolver."
- Press **Sign the guest book**. The app posts `name` to `/sign`, the action answers with a redirect to `/hello`, and the screen opens again with fresh data: "1 signature", and the name in the list.

Both loads are `GET /hello/__data.json?__client=native`, the endpoint the web page already has, answered with only the fields this screen reads. The post is the same action a web `<form method="post" action="/sign">` would reach.

The guest book lives in memory, so it empties whenever the server restarts, which `perk dev` does each time you save a Rust file.

> [!NOTE]
> A phone has no cookie. When an action opens a session, such as a sign-in, the app is handed that session's id as a token, keeps it in the Keychain or the Android Keystore, and sends it with every request after. `examples/account-demo` in the repository signs in that way. See [Native screens](/docs/native-screens/#the-same-session).

## Step 7: Describe the app

`perk native run` made up a name and an id. A store wants real ones. Add a `[native]` section to `perk.toml`:

```toml title=perk.toml
[native]
name = "Greeter"
id = "com.example.greeter"
version = "1.0.0"
build = 1
server = "https://greeter.example.com"
icon = "icon.png"
accent = "#0f6e56"
```

| Key | What to put there |
| --- | --- |
| `name` | The name under the icon. |
| `id` | A reversed domain name you control. It is the app's identity in both stores and cannot change after the first upload. |
| `version` | What the stores show to users. |
| `build` | A whole number. Raise it for every upload, even when `version` stays the same. |
| `server` | Where the released app finds your server. It must be `https://`. [Deploying](/tutorials/deploying/) sets one up. |
| `icon` | A PNG of 1024 by 1024 pixels in the project directory. The App Store refuses one with transparency. |
| `accent` | The colour of buttons, links and anything styled `accent`. |

Leave the `icon` line out until that file exists. Android can do without one. The App Store cannot.

Run the app again and its buttons take the new colour. [Configuration](/docs/configuration/#native) lists every key.

A debug app still talks to `perk dev` on your machine. Only a released app uses `server`.

## Step 8: Build for Google Play

Google Play takes an Android App Bundle signed with an upload key. Make the key once, in the project directory:

```bash
keytool -genkeypair -v -keystore upload.jks -alias upload \
  -keyalg RSA -keysize 2048 -validity 10000
```

`keytool` comes with the JDK. It asks for a password and a few details about you. Keep the file and the password somewhere safe: every later upload of this app must be signed with the same key.

Keep the keystore out of version control:

```text title=.gitignore
*.jks
```

Tell `perk.toml` where it is:

```toml title=perk.toml
[native]
android_keystore = "upload.jks"
```

The password does not go in `perk.toml`, and there is no key for it. `perk native` reads it from the environment. This reads it without showing it or saving it in your shell history:

```bash
read -s PERK_ANDROID_KEYSTORE_PASSWORD && export PERK_ANDROID_KEYSTORE_PASSWORD
```

Then build:

```bash
perk native build android
```

```text
perk native: building `Greeter` 1.0.0 (1) for Android
perk native: wrote target/perk-native/greeter/greeter.aab

Upload it to a release in the Google Play Console.
```

The path is printed in full. In the [Play Console](https://play.google.com/console), create the app, open a testing track or Production, create a release and upload `greeter.aab`. The console walks you through the listing, the content rating and the review.

## Step 9: Build for the App Store

This step needs a Mac and membership of the Apple Developer Program.

1. In Xcode, open Settings, then Accounts, and sign in with your Apple ID.
2. Find your Team ID. It is ten characters, under Membership details on [developer.apple.com/account](https://developer.apple.com/account).
3. Add it to `perk.toml`:

```toml title=perk.toml
[native]
apple_team = "ABCDE12345"
```

Then build:

```bash
perk native build ios
```

Xcode makes the signing certificate and the provisioning profile for `com.example.greeter` if your account does not have them yet. The command writes `target/perk-native/greeter/greeter.ipa` and prints the path.

Create the app in [App Store Connect](https://appstoreconnect.apple.com) with the same bundle id, then upload the `.ipa` with Apple's Transporter app. It shows up under TestFlight after a few minutes, and from there you can send it to testers or submit it for review.

## Step 10: Release again

To ship a change:

1. Deploy the server first, so the resolvers and actions the new screens call are there.
2. Raise `build` in `perk.toml`, and `version` when users should see a new number.
3. Run `perk native build android` and `perk native build ios`, and upload both files.

Old copies of the app stay on people's phones. They keep calling your server with the screens they shipped with, so keep the fields and actions those screens use until you decide to stop. When a server can no longer answer an old app, say so:

```toml title=perk.toml
[native]
version = "1.3.0"
min_version = "1.2.0"
```

An app older than `min_version` shows a screen that asks its user to update, in place of an error.

## What just happened

- **One route, two views.** `hello.perk` and `hello.native.perk` are the same path. The web page and the screen read the same resolver, and each is sent only the fields it reads.
- **Platform widgets.** A runtime written in Swift and one written in Kotlin read the same screen document and draw it with SwiftUI and with Compose. Both must pass the same test vectors, so `name === ""` means the same thing on each phone and on the server.
- **State on the phone, data on the server.** `count` and `name` never leave the phone. The greeting and the guest book are HTTP calls to your Perk app.
- **No project to maintain.** `perk native` writes the Xcode and Gradle projects under `target/` every time, from `perk.toml` and your screens.
- **Secrets stay out of files.** The keystore password comes from the environment, and Apple signing comes from the account in Xcode.

## Next steps

- [Native screens](/docs/native-screens/) is the reference: every widget, attribute and style property, and what the app does on each kind of answer from the server.
- [CLI](/docs/cli/#perk-native) lists the options of `perk native`.
- `examples/todos` and `examples/account-demo` in the repository are larger apps with screens: a list with four actions, and sign-in with a token.
- The [roadmap](/docs/roadmap/#phone-apps) lists what a phone app cannot do yet, such as push notifications and offline writes.
