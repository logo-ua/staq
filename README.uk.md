<p><img src="docs/icon.png" width="96" height="96" alt=""></p>

# STAQ

[English](README.md) | **Українська**

Файловий менеджер з архіватором для Windows. Архіви відкриваються як звичайні папки: зазирніть усередину, витягніть один файл, змініть його й покладіть назад.

### [Завантажити STAQ-Setup.exe](https://logo-ua.github.io/staq/download/STAQ-Setup.exe)

Версія 2.1.1, 6,0 МБ. Windows 10 і 11, 64-розрядна.<br>
Сайт із живим показом: **[logo-ua.github.io/staq](https://logo-ua.github.io/staq/uk/)**

[![STAQ: файловий менеджер з архіватором для Windows](docs/shots/archive-uk.webp)](https://logo-ua.github.io/staq/uk/)

## Встановлення

1. **Відкрийте STAQ-Setup.exe.** Windows може сказати, що не знає видавця, бо інсталятор не має платного підпису. Натисніть «Докладніше», а тоді підтвердьте запуск.
2. **Натисніть «Встановити».** Оберіть мову й натисніть одну велику кнопку. Права адміністратора не потрібні.
3. **Відкрийте STAQ.** Щоб архіви відкривалися в ньому подвійним клацанням, оберіть STAQ у його налаштуваннях: Windows дозволяє вирішити це лише вам.

Якщо браузер не хоче зберігати файл `.exe`, візьміть [той самий інсталятор в архіві ZIP](https://logo-ua.github.io/staq/download/STAQ-Setup.zip).

## Що вміє

- **Давні й рідкісні архіви.** ZIP, RAR, 7z, TAR, ISO, DMG, CAB і ще десятки форматів, аж до ARJ, ACE, LZH та ZOO.
- **Скасування.** Копіювання, переміщення, перейменування й видалення можна повернути назад.
- **Вкладки.** Кілька папок в одному вікні, як у браузері.
- **Чисті «Завантаження».** Те, що лежить там понад місяць, може саме йти в кошик. Спершу STAQ запитає.
- **Однакові назви.** Якщо такий файл уже є, обидва видно поруч, з розміром і датою: замінити, пропустити чи лишити обидва.
- **У меню Провідника.** Права кнопка на архіві: «Розпакувати тут», на папці: «Відкрити у STAQ».
- **Відкритий код.** Код опубліковано за ліцензією MIT.

## Що йде в мережу

Сам STAQ нічого не надсилає: ні статистики, ні назв файлів. Усе лишається на вашому комп’ютері. Архіви він читає завдяки 7-Zip.

Зробив [Gamer Centre](https://logo.ua). Новини: [t.me/Gamer_Centre](https://t.me/Gamer_Centre).

## Вихідний код

Файловий менеджер з архіватором для Windows 10 і 11 (64-розрядних). У версії 1 програма називалася «Гавань», тому всередині досі трапляються `havan` і `app.havan`: це давні внутрішні назви, від них залежать налаштування користувачів.

Вікно – сторінка на Svelte у Microsoft Edge WebView2, решта – Rust і Tauri 2. Архіви читає 7-Zip, а RAR створює власний код програми.

### Як зібрати

Збирається на Linux одразу для Windows. Перевірено на Ubuntu 24.04 з Rust 1.100, Node.js 22 і NSIS 3.09. Rust ставить [rustup](https://rustup.rs), Node.js береться з [nodejs.org](https://nodejs.org). На комп’ютері з Windows те саме має працювати в Ubuntu 24.04 усередині WSL, але там ще не пробували.

```sh
sudo apt install g++-mingw-w64-x86-64-posix nsis
rustup target add x86_64-pc-windows-gnu

(cd ui && npm ci && npm run build)       # сторінка
(cd src-tauri && cargo build --release --target x86_64-pc-windows-gnu --features tauri/custom-protocol)
setup/pack.sh                            # STAQ-Setup.exe і STAQ-Setup.zip
```

Готова програма лежить у `src-tauri/target/x86_64-pc-windows-gnu/release/staq.exe`. Поруч мають бути `WebView2Loader.dll` (Cargo кладе його сам) і `7z.dll`.

`7z.dll` уже зібрано: вона в `src-tauri/windows`. Це 7-Zip 26.06 без жодних змін; зібрати її наново з офіційного коду – `engine/build.sh`.

Сторінку можна дивитися й без програми, з вигаданим комп’ютером: `cd ui && npx vite --mode demo`, далі `http://localhost:5198/?lang=uk`.

### Що де лежить

| Папка | Що в ній |
|---|---|
| `ui` | вікно: `src/components` – частини вікна, `src/lib` – стан, дії, слова, `mock.ts` – вигаданий комп’ютер для браузера; `src/dash` – спільний вигляд усіх програм Gamer Centre |
| `src-tauri/src` | програма: `commands.rs` – усе, про що може попросити сторінка; `jobs.rs` – довга робота; `look.rs` – швидкий перегляд; `sweep.rs` – прибирання «Завантажень»; `harbor.rs` – перетягування файлів |
| `core/src` | файли й архіви без вікна: `archive.rs`, `pack.rs`, `work.rs`; `seven` – розмова з 7-Zip; `rar` – створення RAR 5 за описом формату від RARLAB; `retro.rs` – архіви минулих часів |
| `shell/src` | те, що дає Windows: диски, кошик, буфер обміну, мініатюри, меню Провідника |
| `engine/build.sh` | збирає 7-Zip |
| `setup` | інсталятор, спільний для всіх програм: сценарій `setup.nsi`, частина STAQ у `apps/staq.nsh`, вікно `gc.dll` (код у `gc.cpp`) |
| `native` | художник вікна інсталятора: кольори, форми, шрифт |
| `tools/licenses.py` | збирає ліцензії чужих частин у `src-tauri/windows/licenses.txt` |

### Як змінювати

- Слова п’ятьма мовами: `ui/src/lib/words.ts` (вікно) і `src-tauri/src/words.rs`; слова меню Провідника – у `setup/words.h`.
- Кольори: `ui/src/dash/theme.css`. Іконка: `src-tauri/icons`, значок архівів: `src-tauri/windows/archive.ico`.
- Які файли програма вміє відкривати, перелічено в `setup/apps/staq.nsh`.
- Номер версії: `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`, `ui/package.json`, `setup/pack.sh`.
- Слова, кольори, знаки й інсталятор для всіх програм разом робить папка `dash` з окремого архіву `DASH-source.zip`.

### Перевірки

На Linux вони потребують ще кількох пакетів:

```sh
sudo apt install g++ git make libwebkit2gtk-4.1-dev librsvg2-dev libayatana-appindicator3-dev libxdo-dev

engine/build.sh linux                                               # 7-Zip для Linux, потрібна перевіркам
HAVAN_ENGINE=$PWD/engine/out-linux/7z.so cargo test --manifest-path core/Cargo.toml
cargo test --manifest-path src-tauri/Cargo.toml
```

Частина перевірок бере архіви, зроблені іншими програмами. Їх готує `core/tests/samples.sh <папка>`, а знаходять вони їх за змінною `HAVAN_SAMPLES=<папка>`; без неї ці перевірки пропускаються.

### Де програма лежить на комп’ютері

- Програма: `%LOCALAPPDATA%\STAQ`
- Налаштування: `%LOCALAPPDATA%\app.havan`
- Мова: `HKCU\Software\Gamer Centre\STAQ`, значення `Language` (`en`, `uk`, `ru`, `ro`, `he`); без нього програма говорить англійською

### Чужі частини

Їхні ліцензії зібрано в `src-tauri/windows/licenses.txt`: 7-Zip (LGPL, частини BSD, обмеження unRAR), PDF.js, Tauri та інші бібліотеки Rust, шрифти Exo 2 і Rubik, значки Phosphor, Svelte.

### Ліцензія

Код STAQ опубліковано за [ліцензією MIT](LICENSE): його можна використовувати, змінювати й поширювати, якщо зберегти текст ліцензії. Чужі частини лишаються під своїми ліцензіями, їх названо вище.
