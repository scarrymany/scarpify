# SCARPIFY on the phone

[Русский](README.ru.md)

The phone app is the desktop player. Search, playback, the library, playlists and account-free Spotify import all run through the existing Rust core and the Svelte interface. Android is the build that this repository produces. iOS uses the same Tauri project, but compiling it needs Xcode on macOS, so it is not generated here.

## Why this stack

SCARPIFY is [Tauri 2](https://tauri.app) with a Rust backend and a Svelte 5 interface. It is not an Electron app. A React Native or Capacitor rewrite would have had to reimplement YouTube stream resolution, SoundCloud, Spotify matching, the SQLite library and the audio engine.

Tauri Android keeps that code and adds a native playback service (notification, audio focus, headset unplug). The phone project lives in:

- `src-tauri/gen/android` — the Gradle application
- `src-tauri/android` — the Kotlin media service

Shared UI and commands stay in `src/` and `src-tauri/src`. Desktop-only pieces (tray, terminal mode, Discord) stay behind desktop configuration, so the Windows app is unchanged.

## Build an Android debug APK

Requirements: Node.js 22+, current stable Rust, JDK 17 or newer, Android SDK platform 37, build-tools 37, and NDK `27.2.12479018`. RustyPipe’s QuickJS bindings need `libclang`.

```sh
rustup target add aarch64-linux-android x86_64-linux-android
export JAVA_HOME=/usr/lib/jvm/java-17-openjdk-amd64   # or your JDK 17+
export ANDROID_HOME="$HOME/Android/Sdk"
export NDK_HOME="$ANDROID_HOME/ndk/27.2.12479018"
export PATH="$PATH:$ANDROID_HOME/platform-tools"
# Debian/Ubuntu: sudo apt install libclang-dev
npm ci
npm test
npm run android -- build --debug --target aarch64 --apk
```

The APK is written to `src-tauri/gen/android/app/build/outputs/apk/`. Install it with:

```sh
adb install -r src-tauri/gen/android/app/build/outputs/apk/universal/debug/*.apk
# or the ABI-specific file under apk/arm64/debug/
```

`npm run android -- dev` runs it on a connected device or emulator with hot reload. A debug APK is signed with the Android debug key. Do not publish it.

There is no ready-made APK yet. For a new build to install over an older one, both have to be signed with the same key.

More of the media-session behavior is in [docs/platforms/android.md](../docs/platforms/android.md).

## Library transfer

Settings on either device is the only entry. **Show code** displays a 6-digit code. **Enter code** types the code from the other device. The player bar has no transfer button. There is no QR code.

There is no account and no server on the internet. The same steps run on the phone and on the computer.

1. The device that shows the code binds `GET /v1/handoff` on an ephemeral port and accepts only a private, link-local or loopback IPv4 peer.
2. Every 300 ms it announces a 22-byte UDP packet (`SCY1`, an 8-byte random session id, the TCP port, and the expiry). The 6-digit code is not in the packet. Each private IPv4 interface sends from a socket bound to that interface, to the subnet broadcast, to `255.255.255.255:43121`, and to `239.255.43.21:43121`. A socket bound only to `0.0.0.0` is not enough: on a Windows PC with WSL, Hyper-V, Docker or a VPN, that send leaves the virtual adapter and the phone never hears it.
3. The other device listens on those same sockets for up to 5 seconds and also sends a 4-byte `SCYQ` probe. The device showing the code answers the probe with a unicast copy of the announcement, which still arrives when Android Wi-Fi has filtered the broadcast. On Android the transfer holds a `MulticastLock` and a high-performance Wi-Fi lock for that window. It then calls each private address once with `Authorization: Bearer <code>`. A skewed wall clock does not hide a device; the server enforces the 90 second expiry.
4. The code expires after 90 seconds. The first correct request consumes it. Five wrong codes lock the session. A locked, used, or expired code is refused.
5. The body is the current track, position, queue, repeat and shuffle, plus the library: liked tracks, playlists with their tracks, imported links and custom covers. The receiver merges by playlist id. The same id is not replaced: missing tracks are added, and a custom cover is filled in only when the receiver does not have one. The same imported link is merged even when the ids differ.

Someone on the same Wi-Fi can see the broadcast, but the code is not in it, and a wrong guess is rate limited. HTTP on the LAN can be read by someone on that network. The code is single-use and short-lived, and it is not a login. YouTube and SoundCloud traffic stays on HTTPS inside Rust.

### Check the handoff locally

```sh
cd src-tauri && cargo test --lib handoff
npm test
```

The Rust tests check that a non-local peer is refused, that the UDP announcement does not contain the code, that an older playback-only payload still parses, and that a code works once and locks after five misses.
