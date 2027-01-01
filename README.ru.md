<p align="center">
  <img src="assets/icon.svg" width="88" alt="Логотип SCARPIFY">
</p>

<h1 align="center">SCARPIFY</h1>

<p align="center">
  Музыкальный плеер с открытым исходным кодом для YouTube Music и SoundCloud.<br>
  Без рекламы, без аккаунтов, одна медиатека.
</p>

<p align="center">
  <a href="https://github.com/scarrymany/scarpify/releases/latest"><img src="https://img.shields.io/github/v/release/scarrymany/scarpify?color=ec6a45&label=release" alt="Последний релиз"></a>
  <a href="https://github.com/scarrymany/scarpify/releases"><img src="https://img.shields.io/github/downloads/scarrymany/scarpify/total?color=ec6a45" alt="Скачивания"></a>
  <a href="https://github.com/scarrymany/scarpify/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/scarrymany/scarpify/ci.yml?label=ci" alt="Статус CI"></a>
  <img src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-555" alt="Windows 10 и 11">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/scarrymany/scarpify?color=555" alt="Лицензия GPL-3.0"></a>
</p>

<p align="center">
  <a href="https://github.com/scarrymany/scarpify/releases/latest"><b>Скачать для Windows</b></a> ·
  <a href="README.md">English</a>
</p>

<p align="center">
  <img src="docs/screenshots/playlist.png" alt="SCARPIFY играет плейлист, импортированный из Spotify">
</p>

## Зачем SCARPIFY

Музыка разбросана по сервисам, и каждый хочет аккаунт, подписку или ваше внимание к рекламе. SCARPIFY собирает YouTube Music и SoundCloud в одном спокойном интерфейсе, переносит плейлисты из Spotify по ссылке и хранит медиатеку у вас на компьютере.

## Легче, чем Spotify

<p align="center">
  <img src="docs/resources.ru.svg" width="720" alt="SCARPIFY во время воспроизведения использует 1,3% процессора и около 240 МБ памяти (200 МБ без анимаций), Spotify 2,7% и 835 МБ">
</p>

Замер на одном и том же ПК с Windows 11 во время воспроизведения, суммированы все процессы каждого приложения (у SCARPIFY это включая процессы интерфейса WebView2). Если выключить анимации в настройках, память опускается примерно до 200 МБ. Само ядро на Rust занимает около 11 МБ.

## Возможности

**Прослушивание**
- Поиск треков, исполнителей и плейлистов сразу по YouTube Music и SoundCloud. У каждого трека указан сервис, откуда он взят.
- Страница исполнителя: популярные треки, релизы и похожие исполнители.
- Режим «Авто» сам добавляет в очередь треки, похожие на текущий.
- Синхронизированные тексты песен из LRCLIB.
- Нативное воспроизведение на Rust: трек начинает играть, пока ещё скачивается, громкость выравнивается по данным YouTube.
- Очередь с перетаскиванием, перемешивание и повтор, горячие клавиши.
- Выбор устройства вывода или «системное по умолчанию», которое переключается вслед за Windows при подключении наушников. Трек при этом продолжается с того же места.

**Медиатека**
- Свои плейлисты: создание, переименование прямо в заголовке, добавление треков через правый клик, перетаскивание, своя обложка.
- Импорт публичных плейлистов и альбомов из Spotify, SoundCloud и YouTube Music по ссылке. Треки Spotify подбираются и играют через YouTube Music, аккаунт Spotify не нужен.
- Трек из видео: вставьте ссылку на TikTok, Reels или YouTube Shorts, Shazam назовёт музыку, а вы выберете плейлист, куда её добавить.
- «Найти в плейлистах» показывает, в каких ваших и публичных плейлистах есть трек.
- Любимые треки, недавно прослушанное, закреплённые плейлисты. Всё хранится локально в SQLite.

**Интерфейс**
- Тёмная, светлая и системная тема, шесть акцентных цветов, анимации можно выключить.
- Русский, украинский и английский.
- Статус «Слушает SCARPIFY» в Discord с обложкой и прогрессом.
- Перенос текущего трека, очереди и медиатеки между компьютером и телефоном по одноразовому коду из 6 цифр в вашей сети Wi-Fi. Без аккаунта и облачного сервера. Подробнее в [mobile/README.ru.md](mobile/README.ru.md).

<table>
  <tr>
    <td><img src="docs/screenshots/home.png" alt="Главная"></td>
    <td><img src="docs/screenshots/search.png" alt="Поиск по YouTube Music и SoundCloud"></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/playlist-menu.png" alt="Свой плейлист и меню трека"></td>
    <td><img src="docs/screenshots/settings-light.png" alt="Настройки в светлой теме"></td>
  </tr>
</table>

## Телефон

Приложение для Android — это тот же плеер с тем же интерфейсом и ядром на Rust. Трей, терминальный режим и Discord остаются на компьютере. Готового APK пока нет, приложение нужно собрать из исходников: шаги описаны в [mobile/README.ru.md](mobile/README.ru.md).

## Установка

Скачайте `SCARPIFY_x.y.z_x64-setup.exe` со [страницы последнего релиза](https://github.com/scarrymany/scarpify/releases/latest) и запустите. Права администратора не нужны, язык установки можно выбрать: русский, украинский или английский.

Поддерживаются Windows 10 и 11 (x64). Если WebView2 не установлен, установщик поставит его сам.

Установщик пока не подписан сертификатом, поэтому Windows SmartScreen может попросить подтверждение: нажмите **Подробнее**, затем **Выполнить в любом случае**.

## Горячие клавиши

| Действие | Клавиши |
| --- | --- |
| Пауза / продолжить | `Пробел` |
| Следующий / предыдущий трек | `Ctrl + →` / `Ctrl + ←` |
| Поиск | `Ctrl + L`, `Ctrl + F` или `/` |
| Назад / вперёд | `Alt + ←` / `Alt + →`, боковые кнопки мыши |

## Сборка из исходников

Нужны [Rust](https://rustup.rs) (stable), [Node.js](https://nodejs.org) 20+ и [зависимости Tauri](https://tauri.app/start/prerequisites/) для вашей системы.

```bash
npm install
npm run tauri dev      # сборка для разработки с горячей перезагрузкой
npm run tauri build    # установщик в src-tauri/target/release/bundle
```

Тесты описаны в [английском README](README.md#building-from-source).

## История звёзд

Если SCARPIFY вам пригодился, поставьте звезду: так его проще найти другим.

<p align="center">
<a href="https://star-history.com/#scarrymany/scarpify&Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=scarrymany/scarpify&type=Date&theme=dark">
    <img src="https://api.star-history.com/svg?repos=scarrymany/scarpify&type=Date" width="720" alt="История звёзд SCARPIFY">
  </picture>
</a>
</p>

## Связь

Вопросы и идеи: [issues](https://github.com/scarrymany/scarpify/issues) или автору в [Telegram](https://t.me/yeet17).

## Отказ от ответственности

SCARPIFY не связан с YouTube, Google, SoundCloud, Spotify, Shazam, TikTok, Instagram или Discord. Плеер обращается к общедоступным интерфейсам так же, как их веб-клиенты. Используйте его в соответствии с условиями сервисов и законами вашей страны.

## Лицензия

[GPL-3.0-or-later](LICENSE).
