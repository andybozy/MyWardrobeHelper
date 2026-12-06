use askama::Template;
use axum::extract::Request;
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Response};

use crate::error::AppError;
use crate::infra::{ResponseLogContext, next_request_id};

pub(super) type WebResult<T> = Result<T, WebError>;

pub(super) struct WebError {
    status: StatusCode,
    code: &'static str,
    message: String,
    field: Option<String>,
    sanitized_cause: Option<String>,
}

#[derive(Template)]
#[template(path = "error.html")]
struct ErrorTemplate {
    page_title: &'static str,
    nav_home_active: bool,
    nav_items_active: bool,
    nav_locations_active: bool,
    nav_trips_active: bool,
    nav_status_active: bool,
    status_code: u16,
    error_code: String,
    message: String,
    field: Option<String>,
    correction: &'static str,
    request_id: String,
}

impl From<AppError> for WebError {
    fn from(error: AppError) -> Self {
        let status = error.http_status();
        let sanitized_cause = error.sanitized_cause();
        let (code, message, details) = error.public_parts();
        let field = details
            .as_ref()
            .and_then(|details| details.get("field"))
            .and_then(|field| field.as_str())
            .map(str::to_owned);
        Self {
            status,
            code,
            message,
            field,
            sanitized_cause,
        }
    }
}

impl WebError {
    pub(super) fn new(status: StatusCode, code: &'static str, message: &'static str) -> Self {
        Self {
            status,
            code,
            message: message.to_owned(),
            field: None,
            sanitized_cause: None,
        }
    }

    pub(super) fn internal(cause: &'static str) -> Self {
        Self {
            sanitized_cause: Some(cause.to_owned()),
            ..Self::new(
                StatusCode::INTERNAL_SERVER_ERROR,
                "INTERNAL_ERROR",
                "Internal server error",
            )
        }
    }

    fn from_rejection(status: StatusCode) -> Self {
        match status {
            StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY => Self::new(
                StatusCode::BAD_REQUEST,
                "INVALID_REQUEST",
                "The request could not be read. Check the form fields and submit again.",
            ),
            StatusCode::NOT_FOUND => Self::new(status, "NOT_FOUND", "This page was not found."),
            StatusCode::METHOD_NOT_ALLOWED => Self::new(
                status,
                "METHOD_NOT_ALLOWED",
                "This page does not support that action.",
            ),
            StatusCode::PAYLOAD_TOO_LARGE => Self::new(
                status,
                "REQUEST_TOO_LARGE",
                "The submitted form is too large.",
            ),
            StatusCode::UNSUPPORTED_MEDIA_TYPE => Self::new(
                status,
                "UNSUPPORTED_MEDIA_TYPE",
                "The submitted form format is unsupported.",
            ),
            _ if status.is_server_error() => Self {
                status,
                ..Self::internal("http.rejection")
            },
            _ => Self::new(status, "REQUEST_REJECTED", "The request was rejected."),
        }
    }

    fn correction(&self) -> &'static str {
        match self.code {
            "CSRF_INVALID" => "Reload the page and submit the form again.",
            "USE_MOVE_ENDPOINT" => "Open the item's details and use the move form.",
            "PAIRING_INVALID" => "Get a fresh pairing code and try again.",
            "UNSUPPORTED_MEDIA_TYPE" => "Return to the page and check the form or file type.",
            "REQUEST_TOO_LARGE" | "MEDIA_TOO_LARGE" => {
                "Return to the form and submit less data or a smaller file."
            }
            _ => match self.status {
                StatusCode::BAD_REQUEST => "Go back to the form, correct the input, and try again.",
                StatusCode::UNAUTHORIZED => "Open the sign-in page and try again.",
                StatusCode::FORBIDDEN => "Open the configured local browser address and try again.",
                StatusCode::NOT_FOUND => "Open the relevant list and choose an existing record.",
                StatusCode::METHOD_NOT_ALLOWED => "Open the page and use its available controls.",
                StatusCode::CONFLICT => {
                    "Reload the record, review the current values, and try again."
                }
                StatusCode::SERVICE_UNAVAILABLE => "Try again when the local backend is available.",
                _ => "Try again. If the problem persists, use the request ID when reporting it.",
            },
        }
    }
}

impl IntoResponse for WebError {
    fn into_response(self) -> Response {
        let request_id = next_request_id("http");
        let correction = self.correction();
        let template = ErrorTemplate {
            page_title: "Request could not be completed",
            nav_home_active: false,
            nav_items_active: false,
            nav_locations_active: false,
            nav_trips_active: false,
            nav_status_active: false,
            status_code: self.status.as_u16(),
            error_code: self.code.to_owned(),
            message: self.message,
            field: self.field,
            correction,
            request_id: request_id.clone(),
        };
        let html = template.render().unwrap_or_else(|_| {
            format!("<!doctype html><title>Request failed</title><p>Request failed. Request ID: {request_id}</p>")
        });
        let mut response =
            (self.status, [("x-request-id", request_id)], Html(html)).into_response();
        response.extensions_mut().insert(ResponseLogContext {
            error_code: self.code.to_owned(),
            sanitized_cause: self.sanitized_cause,
        });
        super::no_store(response)
    }
}

pub(super) async fn browser_error_pages(request: Request, next: Next) -> Response {
    let path = request.uri().path();
    let browser_page = ["/api/v1", "/assets", "/media"].iter().all(|prefix| {
        path.strip_prefix(prefix)
            .is_none_or(|suffix| !suffix.is_empty() && !suffix.starts_with('/'))
    });
    let response = next.run(request).await;
    if !browser_page
        || response.extensions().get::<ResponseLogContext>().is_some()
        || !(response.status().is_client_error() || response.status().is_server_error())
    {
        return response;
    }
    let mut error = WebError::from_rejection(response.status()).into_response();
    if let Some(allow) = response.headers().get(header::ALLOW) {
        error.headers_mut().insert(header::ALLOW, allow.clone());
    }
    error
}
