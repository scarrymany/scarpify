# Android

The Android app uses the shared Svelte interface, SQLite library, Rust providers and
rodio/Symphonia player. CPAL uses AAudio, requiring Android 8/API 26 or later. The
committed Gradle project is in `src-tauri/gen/android`; do not rerun `android init`
over it without reviewing changes. Kotlin integration lives in `src-tauri/android`.

## Toolchain and builds

- Node 22.12+ or 24, stable Rust with `aarch64-linux-android` and `x86_64-linux-android`.
- JDK17, Android SDK platform37, build-tools37, NDK27.2.12479018.
- LLVM/libclang for RustyPipe/QuickJS bindgen (`libclang-dev` on Debian-family build
  hosts). Set `LIBCLANG_PATH` if libclang is not on its standard library path.
- Set `JAVA_HOME`, `ANDROID_HOME`, and `NDK_HOME`; add platform-tools to `PATH`.

```sh
npm ci
npm run check
npm test
npm run android -- build --debug --target aarch64 --apk
npm run android -- build --debug --target x86_64 --apk
```

The wrapper supplies the NDK sysroot and Clang builtin headers to bindgen. The
upstream QuickJS crate has no pre-generated Android bindings; substituting Linux
bindings is not safe. Output APKs are under
`src-tauri/gen/android/app/build/outputs/apk`. Install a debug APK with `adb install -r`.
Debug and release builds are both signed with `src-tauri/gen/android/keystore/scarpify-release.jks`
when that folder exists, and with the local debug key otherwise. The folder is ignored by Git:
never commit it. The same signature is what
lets a later APK install over the previous one. The WebView allows cleartext HTTP so
either device can reach the other device's transfer server on the LAN. YouTube Music and SoundCloud
are still requested over HTTPS by the Rust backend. Never publish the smoke-test APK.

`npm run android -- build --target aarch64 --apk` produces the release APK. Updates must
use the same application ID and this signing key; an in-place upgrade preserves app-private
data. Uninstalling removes it.

## Interaction and storage

The layout switches to a library drawer and stacked player below 900 CSS pixels;
all views remain shared with desktop. Track menus are available through a visible
more button, nested menus open on tap, and playlist/queue reorder actions use buttons
so vertical gestures continue to scroll. Android Back dismisses menus/dialogs/queue/
drawer, then navigates history, and finally backgrounds the activity.

SQLite and provider caches use Tauri's app-private directories. UI preferences and
the paused queue use app-private WebView storage. No broad filesystem/media read
permission is requested. The system file chooser grants access to a selected cover;
the image is converted and stored in the library. Inputs resize with the keyboard,
modals scroll, and layout accounts for safe areas.

## Audio and lifecycle

Playback runs in Rust; an Android foreground service provides a MediaSession and
persistent notification. The session carries the track cover as a bitmap so the
lock-screen card can use it as its background, a monochrome app icon, duration and
a seekable position, plus like, repeat and shuffle actions. The metadata also carries
the cover URL when that URL is http or https. Play, pause, next and previous stay
wired to the player. Stock SystemUI draws the bitmap as the card background and
chooses the button slots and the blur; a track with no cover stays a plain card.

HyperOS and MIUI replace `MediaStyle` with their own lock-screen template. The public
session still exposes the large bitmap, compact actions (previous, play, next) and
the custom like, repeat and shuffle actions, but those skins draw a small square thumb
and a tinted card. There is no public API that selects their full-bleed template, and
this app does not call Xiaomi private APIs. On Xiaomi, Redmi and POCO the notification
is colorized with a color sampled from the cover bitmap, which is the tint those skins
actually apply. Other manufacturers keep the uncolored style so the
full-bleed cover is unchanged. Audio-focus handling,
headphone-disconnect pause and a bounded wake lock renewed during playback remain.
Native
pause/stop/focus controls use a Rust channel, not JavaScript timers. Focus loss pauses;
transient loss may resume only if playback was active. Service-start failures abandon
focus and release the wake lock. Swiping the task away stops playback; cold restart
restores the queue paused instead of unexpectedly playing audio. A paused service
stops after ten minutes. The app does not request battery-optimization exemptions.

Android media-session notifications are exempt from the ordinary notification
permission prompt; the manifest requests foreground-media and wake-lock permissions,
not microphone or arbitrary storage permissions. Android 15+ restricts audio focus
and foreground-service starts from the background; failures are surfaced to the UI.

## Explicit differences and verification boundaries

- Desktop Discord IPC is unavailable on Android; Settings explains it and disables
  that switch. There is no equivalent public local Discord mobile IPC API.
- Android controls default audio routing; CPAL exposes devices available to AAudio.
  Physical Bluetooth/wired hotplug still requires device testing.
- Queue advancement and next/previous use the shared WebView queue. Native media
  pause/focus handling is independent. Background advancement must be verified on
  target OS/OEM builds; an emulator is not proof of behavior under OEM battery policies.
- Process death does not auto-resume audio. The restored queue resumes on user action.
- Signing/Play publication and physical-device checks require the maintainer's key
  and hardware; neither is fabricated by successful compilation.

## Offline native QA

`--features smoke-test` is an opt-in Cargo feature that substitutes synthetic search,
import and twelve-second generated MP3 tones. It exercises the real IPC, SQLite,
decoder, output and service while the emulator/network namespace is offline. Search
any non-empty query to find three tracks. This feature is never enabled in release CI.
The tone source is `ffmpeg -f lavfi -i sine=frequency=440:duration=12 -af volume=0.05
-codec:a libmp3lame -b:a 64k tone.mp3` (synthetic, no third-party recording).

Keep debug fixture APK results separate from production build evidence. Record
search/play/pause/seek/queue, background advancement, focus interruption, restart
persistence, rotation, keyboard, Back and file-picker results in the audit matrix.

## Library transfer

Settings is the only place that starts a transfer, on the phone and on the computer.
**Show code** opens a 6-digit code. **Enter code**
types the code shown on the other device. The same protocol works in both directions.
The player bar has no transfer control, and there is no QR code and no camera scan.

The device that shows the code binds `GET /v1/handoff` and announces a UDP
packet that contains a random session id and the port, never the code. Each
private interface sends that packet itself, and answers a probe with a unicast
copy, so a Windows PC that also has a virtual adapter and a Galaxy phone on
Wi-Fi still find each other. Android holds a multicast lock and a
high-performance Wi-Fi lock while the code is up or while a code is being
entered. The other device accepts only a private, link-local or loopback IPv4
peer. The code expires after 90 seconds, works once, and five wrong attempts
lock the session.
The body is the current track, position, queue and library. Details and the local
test are in [mobile/README.md](../../mobile/README.md).
