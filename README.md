# DCTS Desktop Client

The desktop client was created to offer advanced features and security for users. Its fundamentally impossible to implement these features into the web client and still be able to guarantee integrity. Because of that i recommend using the desktop client to anyone wanting to use DCTS for more than just trying it out.

![image-20260414233525726](./assets/image-20260414233525726.png)



------



## Key Features

As mentioned above the desktop client offers some additional features in terms of functionality and security. 

- End-2-End encrypted DMs[^^1]
- Signing and verification of messages sent in a server channel
- User Badge System
- Unique global ID system
- Automatic sign-in

It is planned to add more features to the client, like potential warning popups of malicious servers, server badges and more!



------



## Why it matters

The DCTS server consists of two parts: the server and the web client. Since DCTS is open source and anyone running a server has access to the code, a bad actor could modify their server and or web client code to catch keys, modify messages and more. Thats why encryption can only be fully trusted and be done by the desktop client as its fully isolated from the server and web client. This way its impossible for the server and or client to catch private keys. 

Thanks to the signing features and verification its also impossible to edit messages that have been signed.



------



## Building from source

The client is built with Rust and [Tauri 2](https://tauri.app). Everything lives in `app/`: the desktop client (Windows, Linux, macOS) and the Android and iOS apps.

You need Rust, Node.js and on Linux the [Tauri dependencies](https://tauri.app/start/prerequisites/).

```bash
cd app
npm install
cargo run                # dev build
npx tauri build          # release build + installer
cargo test --lib         # unit tests
```

The compat tests in `app/tests/compat` check crypto and storage against the original Node code (`npm install && npm test` in that folder).

Data is stored in `Documents/dcts` like before, so existing profiles keep working. `DCTS_DATA_DIR` sets a different folder.

### Releases and updates

Publishing a GitHub release builds all apps and attaches them to the release. The version is taken from the tag, so tag releases like `v1.5.0`.

The desktop app checks for new releases on start and every 6 hours, downloads them in the background and installs them when you restart or close it. The Android app asks before it downloads and installs a new APK. Both can be turned off under Account → Client.

Updates are signed. The release workflow needs the secrets `TAURI_SIGNING_PRIVATE_KEY` (and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` if the key has one). The public key is in `app/tauri.conf.json`. A local `npx tauri build` needs `TAURI_SIGNING_PRIVATE_KEY` set as well.

### Android

Needs the Android SDK, NDK and a JDK. The Android project in `app/gen/android` is checked in, so don't run `tauri android init` again.

```bash
cd app
npx tauri android dev
npx tauri android build --apk
```

To sign release builds, create `app/gen/android/keystore.properties` with `storeFile`, `storePassword`, `keyAlias` and `keyPassword`. CI uses the `ANDROID_KEYSTORE_*` secrets for this. Without a keystore the release APK is signed with a debug key that changes with every CI run, so in-app updates only work once a keystore is set up.

New DMs and mentions also arrive while the app is in the background. A foreground service keeps the app alive and the home server is checked every 20 seconds.

### iOS

Needs a Mac with Xcode.

```bash
cd app
npx tauri ios init
npx tauri ios dev
npx tauri ios build
```

iOS pauses apps in the background, so new messages show up once you open the app.

### Changes from the Electron client

The client stays compatible with the old one: same keys, signatures, encryption and file layout. Other changes:

- Server pages can't call sensitive functions like `ExportKey` anymore, and links open in your normal browser.
- Chat, message and server ids are validated before they are used as file names.
- A broken `privatekey.json` gets backed up instead of overwritten.
- The key export QR code works again.
- Logging in to the same server several times at once no longer fails.
- Incoming DMs are checked against the sender's public key.
- Server descriptions and banners are sanitized.
- Empty messages can't be sent anymore.
- Longer network timeouts for mobile connections.
- The default server card shows its info on first start.
- Server mentions show up in the chat list again.



------



## Potential issues

You may get a few warning messages when trying to launch the client because from your computers point of view, the client is unknown and untrusted. You may see an option like `Show More` and a button will appear with `Run anyway` or similar.

Depending on your system your anti virus may flag the client for the same reason: Its unknown to your system and therefore potentially dangerous. You can ignore these messages or allow them. Otherwise you'll need to stick to the web client.

[^^1]: Only works if the public key of you and the receiver is known to the server. If both you and the receiver connected to a server with the client at least once, you can send encrypted messages anyway. Messages sent with the web client wont be encrypted. Past messages sent that have been encrypted will be visible and marked as encrypted, but the content itself isnt visible.
