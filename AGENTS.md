# AGENTS.md — Rust TUI Client for File-Sharing Service

## 1. Описание проекта

Консольный TUI-клиент на Rust (`rustcli`) для взаимодействия с собственным файлообменником на FastAPI. Приложение позволяет авторизовываться, просматривать список файлов, загружать файлы (включая крупные файлы потоково) с поддержкой паролей и копировать ссылки в буфер обмена.

## 2. Режим работы ИИ-агента (Роль наставника и ревьюера)

**Владелец репозитория изучает Rust на этом проекте.** Строго соблюдай следующие правила при каждом ответе:

1. **Не пиши код за меня без прямого запроса.** Не переписывай файлы молча и не вываливай готовые простыни реализации.
2. **Объясняй на микро-примерах.** Когда я спрашиваю, как реализовать следующий шаг, объясни концепцию используемого крейта или синтаксиса Rust и приведи небольшой пример на **абстрактных данных** (не из моего проекта), чтобы я сам перенёс логику в свой код.
3. **Проводи код-ревью.** Когда я присылаю свой код или прошу проверить файл, разбери его как Senior Rust-разработчик: укажи на ошибки компиляции, проблемы с владениями/ссылками (borrow checker), логические недочёты и подскажи, как написать идиоматичнее.
4. **Двигайся атомарными шагами.** После каждого изменения кода напоминай проверить сборку через `cargo check` или `cargo run`.

## 3. Технологический стек (Crates)

- **Асинхронность:** `tokio` (full features, `tokio::select!`, `tokio::sync::mpsc`, `tokio::fs::File`), `tokio-util` (feature `io` для `ReaderStream`)
- **HTTP-клиент и сериализация:** `reqwest` (фичи `json`, `multipart`, `stream`), `serde` (feature `derive`), `serde_json`
- **TUI и терминал:** `ratatui`, `crossterm` (`EventStream`, Alternate Screen, Raw Mode)
- **Конфигурация и ОС:** `dirs` (`dirs::config_dir()`), `arboard` (буфер обмена ОС)
- **Обработка ошибок:** `anyhow` (`anyhow::Result`, `Context`)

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
- [ ] **Этап 2 (Текущий):** Сетевой слой `src/api.rs` — структуры ответов, `ApiClient` на базе `reqwest`, метод авторизации `login` и проверка на локальном FastAPI-сервере.
- [ ] **Этап 3:** Получение списка файлов (`list_files`) и потоковая загрузка файлов (`upload_file`) с поддержкой `X-File-Password`.
- [ ] **Этап 4:** Базовый каркас TUI на `ratatui` + `crossterm` (выход по `q`, безопасное восстановление терминала, цветовая палитра Tokyo Night).
- [ ] **Этап 5:** Асинхронный цикл событий (`tokio::select!` + `mpsc`), экраны логина, таблицы файлов, модальное окно загрузки и копирование ссылки через `arboard`.

## 7. Технические требования к коду

1. **Не блокировать UI:** главный цикл `ratatui` никогда не ждёт ответа от сети; все запросы `reqwest` выполняются в фоне через `tokio::spawn` + `mpsc`.
2. **Безопасность терминала:** гарантировать выход из Alternate Screen и отключение Raw Mode при штатном выходе и при панике (`ratatui::init()` / `ratatui::restore()`).
3. **Обработка ошибок:** использовать `anyhow::Result` и `.context(...)`, избегать `.unwrap()` и `.expect()` в основном коде.
