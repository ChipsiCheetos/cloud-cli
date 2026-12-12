# AGENTS.md — Rust TUI Client for File-Sharing Service

## 1. Описание проекта

Консольный TUI-клиент на Rust (`rustcli`) для взаимодействия с собственным файлообменником на FastAPI. Приложение позволяет авторизовываться, просматривать список файлов, загружать файлы (включая крупные файлы потоково) с поддержкой паролей и копировать ссылки в буфер обмена.

## 2. Режим работы ИИ-агента (Роль наставника и ревьюера)

**Владелец репозитория изучает Rust на этом проекте.** Строго соблюдай следующие правила при каждом ответе:

1. **Не пиши код за меня без прямого запроса.** Не переписывай файлы молча и не вываливай готовые простыни реализации.
2. **Объясняй на микро-примерах.** Когда я спрашиваю, как реализовать следующий шаг, объясни концепцию используемого крейта или синтаксиса Rust и приведи небольшой пример на **абстрактных данных** (не из моего проекта), чтобы я сам перенёс логику в свой код.
3. **Проводи код-ревью.** Когда я присылаю свой код или прошу проверить файл, разбери его как Senior Rust-разработчик: укажи на ошибки компиляции, проблемы с владениями/ссылками (borrow checker), логические недочёты и подскажи, как написать идиоматичнее.
4. **Двигайся атомарными шагами.** После каждого изменения кода напоминай проверить сборку через `cargo check` или `cargo run`.
5. **Любые правки файлов — только после явного согласия владельца.** Сначала озвучь точный список изменений (файлы, что именно меняется, зачем), дождись подтверждения и только потом редактируй. Если изменение требует установки софта/тулчейнов или иных действий в системе — спрашивай отдельно.

## 3. Технологический стек (Crates)

- **Асинхронность:** `tokio` (full features, `tokio::select!`, `tokio::sync::mpsc`, `tokio::fs::File`), `tokio-util` (feature `io` для `ReaderStream`)
- **HTTP-клиент и сериализация:** `reqwest` 0.13 (фичи `json`, `multipart`, `stream`, `form` — в 0.13 метод `.form()` вынесен за отдельный feature-флаг, без него форма OAuth2 не отправится), `serde` (feature `derive`), `serde_json`
- **TUI и терминал:** `ratatui`, `crossterm` (`EventStream`, Alternate Screen, Raw Mode)
- **Конфигурация и ОС:** `dirs` (`dirs::config_dir()`), `arboard` (буфер обмена ОС)
- **Обработка ошибок:** `anyhow` (`anyhow::Result`, `Context`)

> Крейт `appconfig` из ранних версий `Cargo.toml` удалён как неиспользуемый: конфиг пишется через `serde_json` + `std::fs`.

## 4. Архитектура приложения (TEA — The Elm Architecture)

Строго разделяй логику на 4 слоя, не смешивая отрисовку с сетевыми запросами:

- **State (`App`):** единая структура состояния экрана (текущий экран: `Login` / `FileList` / `UploadModal`, список файлов `Vec<FileResponse>`, `TableState` с выбранной строкой, буферы ввода, статусное сообщение, JWT-токен).
- **Message / Event:** `enum` всех событий (`KeyEvent` от терминала, тик таймера, `ApiResponse` от фоновых задач).
- **Update:** обработка событий и изменение `App`. Долгие операции (HTTP, чтение диска) запускаются в `tokio::spawn` и возвращают результат в главный цикл `tokio::select!` через `mpsc::Sender`.
- **View:** чистая функция отрисовки текущего кадра без мутации состояния.
  - Виджеты: `Block`, `Table` + `TableState`, `Paragraph`, `Clear` (для модальных окон поверх таблицы).
  - Верстка: `Layout` и `Constraint` (`Length`, `Percentage`, `Min`).
  - Цветовая схема: **Tokyo Night**.

## 5. Контракт API и схемы данных (FastAPI Backend)

- **Базовый URL:** задаётся в `AppConfig` (по умолчанию `http://127.0.0.1:8000`).
- **Авторизация (`POST /users/login`):** отправка данных в формате `application/x-www-form-urlencoded` (стандартный OAuth2PasswordRequestForm: поле `username` принимает `email`, поле `password` — пароль). Полученный JWT-токен сохраняется в локальный `config.json` через `AppConfig::save()` и передаётся в заголовке `Authorization: Bearer <token>`.
- **Защита файлов:** поддержка заголовка `X-File-Password` при работе с запароленными файлами (`is_password_protected: true`).
- **Загрузка файлов:** отправка через `reqwest::multipart` (`Form`, `Part`). Для больших файлов использовать потоковую передачу с диска через `tokio::fs::File` + `tokio_util::io::ReaderStream` + `reqwest::Body::wrap_stream`, чтобы не загружать весь файл в ОЗУ.

### Реализация сетевого слоя (`src/api.rs`, Этап 2 — готово)

- `ApiClient { base_url: String, http: reqwest::Client }` — `reqwest::Client` создаётся **один раз** на приложение (внутри пул соединений), клонируется дёшево.
- `ApiClient::new(base_url: impl Into<String>) -> anyhow::Result<Self>` — убирает завершающий `/` у `base_url`, ошибку создания клиента отдаёт с `.context(...)`.
- `ApiClient::url(path)` — приватный хелпер склейки `base_url` и эндпоинта (нормализует слэши).
- `ApiClient::login(&self, email: &str, password: &str) -> anyhow::Result<TokenResponse>` — `POST {base}/users/login`, тело `.form(&[("username", email), ("password", password)])`.
- **Ошибки:** `error_for_status()` намеренно **не** используется — он теряет тело ответа. Вместо этого `status` проверяется вручную, тело читается как `String`, при не-2xx возвращается `anyhow::bail!("логин отклонён сервером ({status}): {body}")`, чтобы показать `{"detail": "..."}` от FastAPI.
- **DTO** (`TokenResponse`, `UserResponse`, `FileResponse`, `StatusResponse`) живут в `src/api.rs`, владеют данными (`String`, `Option<...>`) — JSON парсится из локального буфера ответа, ссылки внутрь него невозможны (`DeserializeOwned`).
- **Разделение ответственности:** `ApiClient` ничего не знает про диск. Токен в `AppConfig` и `save()` делает вызывающий код (`main`).

### Точные JSON-схемы ответов сервера (`#[derive(Debug, Clone, Serialize, Deserialize)]`):

1. **TokenResponse (`POST /users/login`):**

```json
{
  "access_token": "jwt-token-string",
  "token_type": "bearer"
}
```

2. **UserResponse (`UserResponseSchema`):**

```json
{
  "id": "uuid-string",
  "email": "user@example.com"
}
```

3. **FileResponse (`FileResponseSchema`):**

```json
{
  "id": "uuid-string",
  "original_name": "document.pdf",
  "checksum": "sha256-hex-string",
  "size_bytes": 1048576,
  "mime_type": "application/pdf",
  "expires_at": "2026-12-31T23:59:59Z", // Option<String>
  "created_at": "2026-12-11T15:00:00Z", // String
  "max_downloads": 5, // Option<i32>
  "download_count": 0, // i32
  "is_password_protected": false, // bool
  "owner_id": "uuid-string" // String
}
```

4. **StatusResponse (`StatusResponseSchema`):**

```json
{
  "status": "ok"
}
```

## 6. План разработки (Roadmap) и текущий статус

- [x] **Этап 1:** Инициализация проекта, базовые зависимости в `Cargo.toml` и модуль локальной конфигурации `src/config.rs` (`AppConfig` с сохранением JWT-токена в `dirs::config_dir()`).
- [x] **Этап 2:** Сетевой слой `src/api.rs` — DTO (`TokenResponse`, `UserResponse`, `FileResponse`, `StatusResponse`), `ApiClient` на базе `reqwest` (один общий `Client`), метод `login` с `application/x-www-form-urlencoded`. Временно проверяется smoke-тестом в `main.rs`; `cargo check` проходит без предупреждений. Ждёт ручной проверки против запущенного FastAPI (см. раздел 9).
- [ ] **Этап 3 (Текущий):** Получение списка файлов (`list_files`) и потоковая загрузка файлов (`upload_file`) с поддержкой `X-File-Password`.
  - Для потоковой загрузки понадобится добавить прямую зависимость `tokio-util` с feature `io` (сейчас её нет в `Cargo.toml`, транзитивно приходит только через `reqwest`).
  - Токен для защищённых ручек: `.bearer_auth(&token)` или `.header(AUTHORIZATION, format!("Bearer {token}"))`.
- [ ] **Этап 4:** Базовый каркас TUI на `ratatui` + `crossterm` (выход по `q`, безопасное восстановление терминала, цветовая палитра Tokyo Night).
- [ ] **Этап 5:** Асинхронный цикл событий (`tokio::select!` + `mpsc`), экраны логина, таблицы файлов, модальное окно загрузки и копирование ссылки через `arboard`. На этом этапе smoke-тест из `main.rs` заменяется TUI-циклом.

## 7. Технические требования к коду

1. **Не блокировать UI:** главный цикл `ratatui` никогда не ждёт ответа от сети; все запросы `reqwest` выполняются в фоне через `tokio::spawn` + `mpsc`.
2. **Безопасность терминала:** гарантировать выход из Alternate Screen и отключение Raw Mode при штатном выходе и при панике (`ratatui::init()` / `ratatui::restore()`).
3. **Обработка ошибок:** использовать `anyhow::Result` и `.context(...)`, избегать `.unwrap()` и `.expect()` в основном коде.
4. **Сборка после каждого шага:** `cargo check` обязателен, финальную проверку функционала делать `cargo run`. Сборка должна быть без предупреждений (неиспользуемый на текущем этапе код помечать `#[allow(dead_code)]` с комментарием, когда будет использован).

## 8. Структура исходников (текущее состояние)

- **`src/main.rs`** — точка входа, `#[tokio::main]`. Сейчас содержит **временный smoke-тест Этапа 2**: `AppConfig::load()` → `ApiClient::new(cfg.base_url)` → `login()` с кредами из переменных окружения → `cfg.save()`. Печатается только первые 8 символов JWT. Будет заменён TUI-циклом на Этапе 5.
  ```powershell
  $env:FILESHARE_EMAIL = "user@example.com"
  $env:FILESHARE_PASSWORD = "..."
  cargo run
  ```
  Негативный кейс (неверный пароль) должен вывести статус и `detail` от сервера — это проверка ветки ручной обработки ошибок.
- **`src/config.rs`** — `AppConfig { base_url, access_token: Option<String> }`, `const DEFAULT_BASE_URL = "http://127.0.0.1:8000"`, методы `dir()` (чистая, без побочных эффектов) / `path()` / `load()` / `save()`. Файл: `<dirs::config_dir()>/fileshare-tui/config.json`. `create_dir_all` вызывается только в `save()`. Все операции с ФС/JSON обёрнуты в `.context(...)`. `Default` реализован **вручную**, а не через `#[derive(Default)]`: производный вариант дал бы пустой `base_url`.
- **`src/api.rs`** — DTO + `ApiClient` (см. раздел 5).
