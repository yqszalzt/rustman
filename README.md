# Rustman

[![CI](https://github.com/yqszalzt/rustman/actions/workflows/ci.yml/badge.svg)](https://github.com/yqszalzt/rustman/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/yqszalzt/rustman)](https://github.com/yqszalzt/rustman/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Platforms](https://img.shields.io/badge/platforms-Linux%20%7C%20macOS%20%7C%20Windows-lightgrey)

Лёгкий нативный HTTP-клиент в духе Postman, написанный на Rust.
Один исполняемый файл, мгновенный запуск, без аккаунтов, рекламы и телеметрии.
Работает на Linux, macOS и Windows.

![Rustman: запрос, ответ, cookies, извлечение переменных и палитра команд](docs/demo.gif)

## Скачать готовую сборку

Последняя версия — на странице [Releases](https://github.com/yqszalzt/rustman/releases/latest).
Rust для этого не нужен.

**Windows** — `rustman-windows-x86_64.zip`

1. Распакуйте архив и запустите `rustman.exe`. Установка не нужна.
2. Программа не подписана, поэтому Windows SmartScreen может показать «Система Windows
   защитила ваш компьютер». Нажмите **Подробнее** → **Выполнить в любом случае**.

**macOS** (Apple Silicon и Intel) — `rustman-macos-universal.zip`

1. Распакуйте архив и перетащите `Rustman.app` в папку «Программы».
2. Приложение не нотаризовано Apple, поэтому при первом запуске macOS его заблокирует.
   Откройте **Системные настройки → Конфиденциальность и безопасность**, внизу нажмите
   **Всё равно открыть** (на macOS 14 и более ранних можно просто правый клик по приложению →
   **Открыть**). Или одной командой в Терминале:

   ```bash
   xattr -dr com.apple.quarantine /Applications/Rustman.app
   ```

**Linux** (x86_64) — `rustman-linux-x86_64.tar.gz`

```bash
tar -xzf rustman-linux-x86_64.tar.gz
./rustman/rustman
```

Нужен графический стек с Vulkan или OpenGL (обычно уже есть вместе с драйверами
видеокарты). Чтобы в доке и меню приложений была иконка Rustman, установите ярлык —
см. «Ярлык и иконка в доке» в разделе [Linux](#linux) ниже.

Если готовой сборки для вашей системы нет — соберите из исходников (ниже), это
несколько команд.

## Возможности

- **Коллекции → папки → запросы** с любой вложенностью: создание, переименование,
  дублирование, перетаскивание мышью и перемещение вверх/вниз, удаление (с подтверждением),
  поиск по имени и URL.
- **Методы** GET, POST, PUT, PATCH, DELETE, HEAD, OPTIONS.
- **Query-параметры** синхронизируются с URL в обе стороны; выключенные параметры сохраняются.
- **Авторизация**: наследование от родителя, без авторизации, Bearer Token, Basic Auth,
  API Key (в заголовке или в query). Авторизацию можно задать на коллекции или папке —
  запросы с «Inherit auth from parent» используют ближайшую.
- **Заголовки** с описаниями и переключателями. В узкой панели (уже ~620 px) столбец
  описаний скрывается, сами описания сохраняются.
- **Тело запроса**: none, form-data (текстовые поля и файлы), x-www-form-urlencoded,
  raw (JSON, Text, XML, HTML, JavaScript) с подсветкой JSON и кнопкой Beautify, binary —
  любой файл целиком.
- **Импорт cURL**: вставьте команду `curl …` прямо в поле URL (или **+** → **Import cURL…**) —
  метод, URL, заголовки, тело, файлы и Basic-авторизация заполнятся сами. Понимает
  «Copy as cURL» из Chrome и Firefox, в том числе вариант для Windows cmd.
- **Переменные** `{{name}}` в URL, параметрах, заголовках, авторизации и теле:
  переменные коллекции и окружения (окружение имеет приоритет). Окна для управления
  окружениями (dev / staging / prod) и быстрый выбор активного окружения в верхней панели.
- **Переменные из ответа** (вкладка **Extract**): после каждого успешного ответа значение
  из JSON (`data.items[0].id`), заголовка, cookie или кода статуса сохраняется в переменную
  активного окружения (или коллекции) — например, `token` после логина.
- **Cookies**: полученные cookies хранятся и отправляются автоматически (RFC 6265, с учётом
  домена, пути, срока и Secure), в том числе cookies промежуточных редиректов. Вкладка
  **Cookies** в ответе показывает, что пришло; менеджер cookies позволяет смотреть,
  добавлять, править, отключать и удалять cookies для любого домена до отправки.
- **История** отправленных запросов, сгруппированная по времени: открыть, восстановить
  в исходный запрос, сохранить как новый, скопировать как cURL.
- **Вкладки**: перетаскивание для смены порядка, меню всех вкладок, переключение
  с клавиатуры.
- **Палитра команд** (`Ctrl+K`): нечёткий поиск по запросам и командам.
- **Просмотр ответа**: статус, время, размер, число редиректов, красиво отформатированный
  JSON с подсветкой, режим Raw, заголовки, cookies, копирование тела, сохранение тела в файл
  (в том числе бинарного).
- **Copy as cURL** — готовая команда в буфер обмена.
- **Импорт и экспорт** коллекций Postman v2.0 / v2.1.
- **Автосохранение** рабочего пространства и истории (через 1 секунду после изменения
  и при закрытии окна).
- Тёмная (по умолчанию) и светлая темы, расположение панелей «запрос над ответом» или
  «рядом», масштаб интерфейса 50–200 %, строка состояния, настройки таймаута, редиректов,
  проверки TLS, cookies и истории.

![Rustman, тёмная тема](docs/screenshot-dark.png)

![Rustman, светлая тема](docs/screenshot-light.png)

## Горячие клавиши

На macOS вместо `Ctrl` используется `⌘` — кроме `Ctrl+Tab` и `Ctrl+Shift+Tab`,
которые и на macOS работают с `Ctrl`.

| Клавиши        | Действие                        |
|----------------|---------------------------------|
| `Ctrl+K`, `Ctrl+P` | Палитра команд              |
| `Ctrl+Enter`   | Отправить запрос                |
| `Enter` в URL  | Отправить запрос                |
| `Ctrl+L`       | Перейти к полю URL              |
| `Ctrl+N`       | Новый запрос                    |
| `Ctrl+S`       | Сохранить сейчас                |
| `Ctrl+W`       | Закрыть вкладку                 |
| `Ctrl+Tab`, `Ctrl+Shift+Tab` | Следующая / предыдущая вкладка |
| `Ctrl+1` … `Ctrl+9` | Перейти к вкладке (9 — последняя) |
| `Ctrl+=`, `Ctrl+-`, `Ctrl+0` | Масштаб интерфейса |
| Средняя кнопка мыши по вкладке | Закрыть вкладку |
| Правая кнопка мыши в дереве    | Меню действий   |

## Где хранятся данные

Рабочее пространство (коллекции, окружения, cookies, настройки, открытые вкладки) лежит
в файле `workspace.json`, история отправленных запросов (последние 200) — рядом,
в `history.json`:

| ОС      | Путь |
|---------|------|
| Linux   | `~/.local/share/rustman/workspace.json` (или `$XDG_DATA_HOME/rustman/`) |
| macOS   | `~/Library/Application Support/dev.Rustman.Rustman/workspace.json` |
| Windows | `%APPDATA%\Rustman\Rustman\data\workspace.json` |

Точный путь показан на стартовом экране, когда не открыта ни одна вкладка.
Запись атомарная (временный файл + переименование). Если файл повреждён, Rustman
сохраняет его копию рядом (`workspace.corrupt-<время>.json` или
`history.corrupt-<время>.json`) и открывает пример или пустую историю.
В истории хранятся снимки запросов вместе с авторизацией, так же как в `workspace.json`;
запись истории можно выключить в настройках.

## Сборка из исходников

Нужен Rust 1.92 или новее и C-компилятор вашей ОС. Первая сборка идёт несколько минут
(компилируются зависимости), следующие — секунды. Выберите свою систему.

### Linux

1. C-инструменты.

   Debian / Ubuntu:

   ```bash
   sudo apt install build-essential pkg-config libwayland-dev libxkbcommon-dev git
   ```

   Fedora:

   ```bash
   sudo dnf install gcc pkgconf-pkg-config wayland-devel libxkbcommon-devel git
   ```

   Arch:

   ```bash
   sudo pacman -S base-devel git
   ```

2. Rust (если ещё не установлен; обновить: `rustup update`):

   ```bash
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   ```

   После установки откройте новый терминал.

3. Скачайте и запустите:

   ```bash
   git clone https://github.com/yqszalzt/rustman.git
   cd rustman
   cargo run --release
   ```

   Готовый файл — `target/release/rustman`, его можно скопировать куда угодно.

4. Установка (необязательно): `cargo install --path .` положит `rustman` в `~/.cargo/bin`,
   после этого приложение запускается командой `rustman`.

   **Ярлык и иконка в доке.** На Wayland (по умолчанию в Ubuntu и Fedora) окно не может
   само передать свою иконку: док и меню берут её из ярлыка `rustman.desktop`. Без ярлыка
   в доке будет стандартная шестерёнка. Установите иконку (из исходников —
   `assets/icon-256.png`, из архива релиза — `rustman/rustman.png`):

   ```bash
   install -Dm644 assets/icon-256.png ~/.local/share/icons/hicolor/256x256/apps/rustman.png
   ```

   и создайте файл `~/.local/share/applications/rustman.desktop`. В `Exec=` — полный путь
   к `rustman`; если в пути есть пробелы, возьмите его в двойные кавычки:

   ```ini
   [Desktop Entry]
   Type=Application
   Name=Rustman
   Comment=Lightweight HTTP client
   Exec=/home/<пользователь>/.cargo/bin/rustman
   Icon=rustman
   Terminal=false
   Categories=Development;
   StartupWMClass=rustman
   StartupNotify=true
   ```

   Файл должен называться именно `rustman.desktop`: по этому имени система связывает
   ярлык с окном. Уже открытое окно перезапустите. Rustman появится в меню приложений,
   оттуда его можно закрепить в доке.

Диалоги открытия и сохранения файлов работают через xdg-desktop-portal (есть в GNOME,
KDE и большинстве окружений).

### Windows

1. Скачайте и запустите `rustup-init.exe` с [rustup.rs](https://rustup.rs).
   Если установщик сообщит, что нет Visual Studio C++ Build Tools, выберите вариант
   **1) Quick install via the Visual Studio Community installer** — он сам поставит MSVC
   и Windows SDK. (Вручную: [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/)
   с компонентом «Разработка классических приложений на C++».)
2. Установите [Git для Windows](https://git-scm.com/download/win) — или скачайте исходники
   архивом: на странице репозитория **Code → Download ZIP** и распакуйте.
3. Откройте **новое** окно PowerShell и выполните:

   ```powershell
   git clone https://github.com/yqszalzt/rustman.git
   cd rustman
   cargo run --release
   ```

4. Готовый файл — `target\release\rustman.exe`. Он не зависит от исходников: его можно
   скопировать куда угодно и сделать ярлык на рабочем столе.

NASM и CMake не нужны: проект собирает TLS-библиотеку из готовых объектных файлов
(см. `.cargo/config.toml`).

### macOS

1. Инструменты командной строки Xcode (компилятор и git):

   ```bash
   xcode-select --install
   ```

2. Rust:

   ```bash
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   ```

   После установки откройте новое окно Терминала.

3. Скачайте и запустите:

   ```bash
   git clone https://github.com/yqszalzt/rustman.git
   cd rustman
   cargo run --release
   ```

   Готовый файл — `target/release/rustman`. `cargo install --path .` положит его
   в `~/.cargo/bin`, после этого приложение запускается командой `rustman`.
   Собранное на своём Mac приложение Gatekeeper не блокирует.

## Импорт из Postman

1. В Postman: правый клик по коллекции → **Export** → **Collection v2.1** → сохранить файл.
2. В Rustman: кнопка **+** справа от заголовка «Collections» → **Import Postman collection…** → выбрать файл.

Переносятся папки, запросы, методы, URL и query-параметры, заголовки, тела
(raw, form-data вместе с файловыми полями, x-www-form-urlencoded, binary; GraphQL
превращается в raw JSON), авторизация (Bearer, Basic, API Key, No Auth) и переменные
коллекции. Из test-скриптов переносятся простые строки вида
`pm.environment.set("token", pm.response.json().data.token)` (а также
`pm.collectionVariables.set`, `pm.globals.set`, `pm.response.headers.get`,
`pm.cookies.get`, `pm.response.code`) — они становятся правилами вкладки **Extract**.
Остальной код скриптов, pre-request-скрипты и OAuth не переносятся.

Экспорт: правый клик по коллекции → **Export…** — получится файл формата
Postman v2.1, который можно импортировать обратно в Postman. Правила **Extract**
экспортируются как строки `pm.environment.set(...)` test-скрипта.

## Разработка

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
```

Те же проверки запускает CI (`.github/workflows/ci.yml`) на каждый push в `main`
и на pull request: форматирование и clippy на Linux, тесты на Linux, Windows и macOS.

Скриншоты интерфейса рисуются без окна, в тесте (файлы — в `target/screenshots/`):

```bash
cargo test -p rustman screenshots -- --ignored
```

Демо-GIF для README (`docs/demo.gif`) собирается из кадров такого же теста; нужен ffmpeg:

```bash
cargo test -p rustman demo -- --ignored
sh tools/make-demo.sh
```

### Иконка

Исходник — `assets/icon.svg`, рядом лежат PNG 16–512 px: `icon-256.png` — иконка окна,
`icon-64.png` — логотип в верхней панели. После правки SVG пересоберите PNG
(утилита `tools/svg2png` не входит в workspace и собирается отдельно):

```bash
cargo build --release --manifest-path tools/svg2png/Cargo.toml
tools/svg2png/target/release/svg2png assets/icon.svg assets 16 32 48 64 128 256 512
tools/svg2png/target/release/svg2png --ico assets/icon.svg assets/icon.ico 16 24 32 48 64 128 256
```

`assets/icon.ico` встраивается в `rustman.exe` при сборке на Windows (`build.rs`), поэтому
Проводник показывает иконку Rustman.

### Шрифты

Интерфейс использует [Inter](https://github.com/rsms/inter) и
[JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) (`assets/fonts/`), оба под
лицензией SIL Open Font License 1.1 — тексты лицензий лежат рядом со шрифтами.

### Релиз

Готовые сборки для Releases собирает GitHub Actions (`.github/workflows/release.yml`):
поднимите версию в `Cargo.toml` (`[workspace.package] version`), затем

```bash
git tag v0.2.0
git push origin v0.2.0
```

Через 10–15 минут на странице Releases появятся `rustman-windows-x86_64.zip`,
`rustman-macos-universal.zip` (Apple Silicon + Intel) и `rustman-linux-x86_64.tar.gz`.
Собрать без публикации можно вручную: **Actions → Release → Run workflow**.

### Структура

Проект — Cargo workspace:

| Крейт | Назначение |
|-------|------------|
| `crates/core` | модель данных, JSON-форматирование |
| `crates/ui-kit` | тема, шрифты, иконки и общие виджеты (таблицы, авторизация, редактор кода) |
| `crates/engine` | переменные, подготовка и отправка запросов (ureq), редиректы, извлечение значений из ответа, cURL |
| `crates/cookies` | хранилище cookies (RFC 6265): разбор Set-Cookie, выбор cookies для запроса |
| `crates/curl` | разбор команд `curl` |
| `crates/store` | операции с деревом, загрузка/сохранение рабочего пространства и истории |
| `crates/postman` | импорт/экспорт Postman Collection |
| `crates/sidebar` | дерево коллекций и история |
| `crates/editor` | редактор запроса |
| `crates/response` | просмотр ответа |
| `crates/panels` | настройки папок, окна окружений, cookies, импорта cURL и настроек |
| `src/` | приложение (eframe/egui): вкладки, палитра команд, строка состояния |

## Лицензия

MIT — см. [LICENSE](LICENSE).
