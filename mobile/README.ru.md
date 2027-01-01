# SCARPIFY на телефоне

[English](README.md)

Приложение для телефона — это тот же плеер, что и на компьютере: поиск, воспроизведение, медиатека, плейлисты и импорт из Spotify без аккаунта работают на том же ядре на Rust и том же интерфейсе на Svelte. Этот репозиторий собирает версию для Android. Для iOS подходит тот же проект Tauri, но его нужно компилировать в Xcode на macOS.

Проект для телефона лежит в двух папках:

- `src-tauri/gen/android` — приложение Gradle
- `src-tauri/android` — сервис воспроизведения на Kotlin

## Сборка отладочного APK

Понадобятся Node.js 22+, актуальный стабильный Rust, JDK 17 или новее, Android SDK platform 37, build-tools 37 и NDK `27.2.12479018`. Для привязок QuickJS в RustyPipe нужен `libclang`.

```sh
rustup target add aarch64-linux-android x86_64-linux-android
export JAVA_HOME=/usr/lib/jvm/java-17-openjdk-amd64   # или ваш JDK 17+
export ANDROID_HOME="$HOME/Android/Sdk"
export NDK_HOME="$ANDROID_HOME/ndk/27.2.12479018"
export PATH="$PATH:$ANDROID_HOME/platform-tools"
# Debian/Ubuntu: sudo apt install libclang-dev
npm ci
npm test
npm run android -- build --debug --target aarch64 --apk
```

APK появится в `src-tauri/gen/android/app/build/outputs/apk/`. Установка:

```sh
adb install -r src-tauri/gen/android/app/build/outputs/apk/universal/debug/*.apk
```

Готового APK пока нет. Чтобы новая сборка ставилась поверх старой, обе должны быть подписаны одним ключом.

## Перенос медиатеки

Перенос запускается только из настроек, на любом из устройств, и работает в обе стороны:

1. На одном устройстве нажмите **Показать код**.
2. На другом нажмите **Ввести код** и введите 6 цифр.

Оба устройства должны быть в одной локальной сети. Код действует 90 секунд, срабатывает один раз и блокируется после пяти ошибок. Аккаунт и облачный сервер не нужны.

Переносятся текущий трек, позиция, очередь и медиатека: любимые треки, плейлисты, импортированные ссылки и обложки. Плейлисты объединяются: существующие не заменяются, добавляются только недостающие треки. Очередь и текущий трек заменяются.

Данные идут по локальной сети через HTTP, поэтому их может прочитать тот, кто подключён к той же сети.

Как устроен протокол, описано в [английской версии](README.md#library-transfer).
