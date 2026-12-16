use reqwest::StatusCode;
use serde_json::Value;

/// Типизированная ошибка сетевого слоя.
#[derive(Debug)]
pub enum ApiError {
    Unauthorized(String),
    Forbidden(String),
    NotFound(String),
    BadRequest(String),
    Server { status: u16, message: String },
    Network(String),
    Io(String),
    Parse(String),
}

impl ApiError {
    pub fn is_unauthorized(&self) -> bool {
        matches!(self, Self::Unauthorized(_))
    }

    /// Превращает не-2xx ответ в вариант по коду статуса.
    /// Причину берём из FastAPI `detail`, иначе — канонический текст статуса.
    pub(super) fn from_status(status: StatusCode, body: &str) -> Self {
        let message = parse_detail(body).unwrap_or_else(|| {
            status
                .canonical_reason()
                .unwrap_or("request failed")
                .to_owned()
        });

        match status.as_u16() {
            401 => Self::Unauthorized(message),
            403 => Self::Forbidden(message),
            404 => Self::NotFound(message),
            400..=499 => Self::BadRequest(message),
            status => Self::Server { status, message },
        }
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unauthorized(message) => write!(f, "unauthorized: {message}"),
            Self::Forbidden(message) => write!(f, "forbidden: {message}"),
            Self::NotFound(message) => write!(f, "not found: {message}"),
            Self::BadRequest(message) => write!(f, "bad request: {message}"),
            Self::Server { status, message } => write!(f, "server error {status}: {message}"),
            Self::Network(message) => write!(f, "network error: {message}"),
            Self::Io(message) => write!(f, "file error: {message}"),
            Self::Parse(message) => write!(f, "unexpected response: {message}"),
        }
    }
}

impl std::error::Error for ApiError {}

/// Достаёт человекочитаемую причину из тела ошибки FastAPI:
/// `{"detail":"..."}` или `{"detail":[{"msg":"...", ...}]}`.
fn parse_detail(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;

    match value.get("detail")? {
        Value::String(text) => {
            let text = text.trim();
            (!text.is_empty()).then(|| text.to_owned())
        }
        Value::Array(items) => {
            let messages: Vec<&str> = items
                .iter()
                .filter_map(|item| item.get("msg")?.as_str())
                .map(str::trim)
                .filter(|message| !message.is_empty())
                .collect();
            (!messages.is_empty()).then(|| messages.join("; "))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{ApiError, parse_detail};
    use reqwest::StatusCode;

    #[test]
    fn extracts_string_detail() {
        assert_eq!(
            parse_detail(r#"{"detail":"Incorrect email or password"}"#),
            Some("Incorrect email or password".to_owned())
        );
    }

    #[test]
    fn joins_validation_error_messages() {
        let body = r#"{
            "detail": [
                {"loc": ["body", "file"], "msg": "Field required", "type": "missing"},
                {"loc": ["body", "ttl_seconds"], "msg": "Input should be greater than 0", "type": "greater_than"}
            ]
        }"#;
        assert_eq!(
            parse_detail(body),
            Some("Field required; Input should be greater than 0".to_owned())
        );
    }

    #[test]
    fn ignores_bodies_without_usable_detail() {
        assert_eq!(parse_detail(r#"{"detail":""}"#), None);
        assert_eq!(parse_detail(r#"{"detail":[]}"#), None);
        assert_eq!(parse_detail(r#"{"detail":123}"#), None);
        assert_eq!(parse_detail(r#"{"error":"boom"}"#), None);
        assert_eq!(parse_detail("plain text"), None);
        assert_eq!(parse_detail(""), None);
    }

    #[test]
    fn maps_statuses_to_typed_variants() {
        let unauthorized =
            ApiError::from_status(StatusCode::UNAUTHORIZED, r#"{"detail":"invalid token"}"#);
        assert!(unauthorized.is_unauthorized());
        assert_eq!(unauthorized.to_string(), "unauthorized: invalid token");

        assert!(matches!(
            ApiError::from_status(StatusCode::FORBIDDEN, r#"{"detail":"not yours"}"#),
            ApiError::Forbidden(ref message) if message == "not yours"
        ));
        assert!(matches!(
            ApiError::from_status(StatusCode::NOT_FOUND, ""),
            ApiError::NotFound(ref message) if message == "Not Found"
        ));
        assert!(matches!(
            ApiError::from_status(StatusCode::UNPROCESSABLE_ENTITY, r#"{"detail":[{"msg":"bad field"}]}"#),
            ApiError::BadRequest(ref message) if message == "bad field"
        ));
        assert!(matches!(
            ApiError::from_status(StatusCode::INTERNAL_SERVER_ERROR, ""),
            ApiError::Server { status: 500, ref message } if message == "Internal Server Error"
        ));
    }

    #[test]
    fn display_is_short_and_has_no_json_braces() {
        let error = ApiError::from_status(
            StatusCode::UNPROCESSABLE_ENTITY,
            r#"{"detail":[{"loc":["body","file"],"msg":"Field required"}]}"#,
        );
        let text = error.to_string();
        assert_eq!(text, "bad request: Field required");
        assert!(!text.contains('{') && !text.contains('}'));
    }
}
