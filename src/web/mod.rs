mod error;
mod operator_sessions;

use askama::Template;
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Instant;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::extract::rejection::FormRejection;
use axum::extract::{
    ConnectInfo, Extension, Form, FromRequest, MatchedPath, OriginalUri, Path, Query, State,
};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;

use error::{WebError, WebResult, browser_error_pages};
use operator_sessions::{CsrfToken, OperatorSessions};

use crate::api::{self, media_transport};
use crate::app::{AppContext, shutdown};
use crate::domain::patch::{Change, PatchItemRequest, PatchTripItemRequest, PatchTripRequest};
use crate::domain::{
    HealthSnapshot, Item, ItemFilter, ItemMedia, Location, Movement, NewItem, NewLocation,
    NewPairingApproval, NewTrip, NewTripItem, Trip,
};
use crate::error::{AppError, AppResult, ITEM_MISSING, TRIP_MISSING};
use crate::infra::media_storage::MediaStorage;
use crate::infra::{
    LogLevel, ResponseLogContext, log_operation, next_request_id, with_transport_surface,
};

#[derive(Clone)]
struct WebState {
    context: AppContext,
    operator_sessions: OperatorSessions,
}

const OPERATOR_COOKIE: &str = "mwh_operator";
const LOGIN_COOKIE: &str = "mwh_login";
const MAX_FORM_BYTES: usize = 2 * 1024 * 1024;

#[derive(Template)]
#[template(path = "login.html")]
struct OperatorLoginTemplate {
    csrf_token: String,
    error_message: Option<String>,
    request_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OperatorLoginForm {
    credential: String,
    csrf_token: String,
}

#[derive(Debug, Clone)]
struct StatCard {
    label: &'static str,
    value: String,
    detail: String,
}

#[derive(Debug, Clone)]
struct ListEntry {
    title: String,
    subtitle: String,
    meta: String,
}

#[derive(Debug, Clone)]
struct FilterSummary {
    title: String,
    value: String,
}

#[derive(Debug, Clone)]
struct TripRow {
    id: String,
    name: String,
    destination: String,
    date_range: String,
}

#[derive(Debug, Clone)]
struct LocationOption {
    id: String,
    label: String,
}

#[derive(Debug, Clone)]
struct LocationRow {
    id: String,
    path: String,
    location_type: String,
    parent: String,
}

#[derive(Debug, Clone)]
struct MovementView {
    moved_at: String,
    from_location: String,
    to_location: String,
    reason: String,
    notes: String,
}

#[derive(Debug, Clone)]
struct ItemField {
    label: &'static str,
    value: String,
}

#[derive(Debug, Clone)]
struct MediaView {
    url: String,
    delete_url: String,
    media_kind: String,
    original_filename: String,
    caption: String,
    mime_type: String,
    file_size_label: String,
}

#[derive(Debug, Clone)]
struct ItemDetailView {
    id: String,
    name: String,
    edit_url: String,
    delete_url: String,
    upload_url: String,
    move_url: String,
}

#[derive(Debug, Clone)]
struct TripDetailView {
    id: String,
    name: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct ItemFormView {
    name: String,
    category: String,
    subcategory: String,
    brand: String,
    size: String,
    color_primary: String,
    color_secondary: String,
    material: String,
    season: String,
    usage_contexts: String,
    formality: String,
    status: String,
    lifecycle_state: String,
    remembered_last_used: String,
    recorded_use_dates: String,
    production_date: String,
    acquired_on: String,
    purchase_price: String,
    acquisition_source: String,
    provenance_type: String,
    care_instructions: String,
    last_cleaned_on: String,
    last_repaired_on: String,
    needs_repair: bool,
    condition_level: String,
    condition_issues: String,
    fit_notes: String,
    alteration_notes: String,
    notes: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct TripFormView {
    name: String,
    destination: String,
    start_date: String,
    end_date: String,
    trip_type: String,
    luggage_type: String,
    notes: String,
}

#[derive(Debug, Clone)]
struct TripItemView {
    id: String,
    item_name: String,
    form: TripItemEditFields,
    edit_baseline: String,
    update_url: String,
    delete_url: String,
}

#[derive(Debug, Clone)]
struct ItemOption {
    id: String,
    label: String,
}

#[derive(Debug, Deserialize)]
struct ItemFormData {
    name: Option<String>,
    edit_baseline: Option<String>,
    category: Option<String>,
    subcategory: Option<String>,
    brand: Option<String>,
    size: Option<String>,
    color_primary: Option<String>,
    color_secondary: Option<String>,
    material: Option<String>,
    season: Option<String>,
    usage_contexts: Option<String>,
    formality: Option<String>,
    status: Option<String>,
    lifecycle_state: Option<String>,
    current_location_id: Option<String>,
    remembered_last_used: Option<String>,
    recorded_use_dates: Option<String>,
    production_date: Option<String>,
    acquired_on: Option<String>,
    purchase_price: Option<String>,
    acquisition_source: Option<String>,
    provenance_type: Option<String>,
    care_instructions: Option<String>,
    last_cleaned_on: Option<String>,
    last_repaired_on: Option<String>,
    needs_repair: Option<String>,
    needs_repair_present: Option<String>,
    condition_level: Option<String>,
    condition_issues: Option<String>,
    fit_notes: Option<String>,
    alteration_notes: Option<String>,
    notes: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LocationFormData {
    name: Option<String>,
    location_type: Option<String>,
    parent_id: Option<String>,
    notes: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MoveItemFormData {
    to_location_id: Option<String>,
    reason: Option<String>,
    notes: Option<String>,
}

#[derive(Debug, Deserialize, Default)]
struct ItemFilterQuery {
    q: Option<String>,
    category: Option<String>,
    brand: Option<String>,
    season: Option<String>,
    current_location_id: Option<String>,
    status: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TripFormData {
    name: Option<String>,
    edit_baseline: Option<String>,
    destination: Option<String>,
    start_date: Option<String>,
    end_date: Option<String>,
    trip_type: Option<String>,
    luggage_type: Option<String>,
    notes: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TripItemFormData {
    item_id: Option<String>,
    planned_day: Option<String>,
    status: Option<String>,
    notes: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TripItemUpdateFormData {
    edit_baseline: Option<String>,
    planned_day: Option<String>,
    status: Option<String>,
    notes: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct TripItemEditFields {
    planned_day: String,
    status: String,
    notes: String,
}

#[derive(Template)]
#[template(path = "home.html")]
struct HomeTemplate {
    page_title: &'static str,
    nav_home_active: bool,
    nav_items_active: bool,
    nav_locations_active: bool,
    nav_trips_active: bool,
    nav_status_active: bool,
    stats: Vec<StatCard>,
    has_recent_items: bool,
    has_recent_locations: bool,
    has_recent_trips: bool,
    recent_items: Vec<ListEntry>,
    recent_locations: Vec<ListEntry>,
    recent_trips: Vec<ListEntry>,
    category_summaries: Vec<FilterSummary>,
    status_summaries: Vec<FilterSummary>,
}

#[derive(Template)]
#[template(path = "status.html")]
struct StatusTemplate {
    page_title: &'static str,
    nav_home_active: bool,
    nav_items_active: bool,
    nav_locations_active: bool,
    nav_trips_active: bool,
    nav_status_active: bool,
    health: HealthSnapshot,
}

#[derive(Template)]
#[template(path = "items.html")]
struct ItemsTemplate {
    page_title: &'static str,
    nav_home_active: bool,
    nav_items_active: bool,
    nav_locations_active: bool,
    nav_trips_active: bool,
    nav_status_active: bool,
    has_items: bool,
    items: Vec<ListEntry>,
    filters: ItemFilterQuery,
    location_options: Vec<LocationOption>,
}

#[derive(Template)]
#[template(path = "item_form.html")]
struct ItemFormTemplate {
    csrf_token: String,
    edit_baseline: Option<String>,
    page_title: &'static str,
    nav_home_active: bool,
    nav_items_active: bool,
    nav_locations_active: bool,
    nav_trips_active: bool,
    nav_status_active: bool,
    heading: &'static str,
    submit_label: &'static str,
    action_url: String,
    analysis_api_url: String,
    suggestion_import_api_url: String,
    suggestion_format: String,
    suggestion_bootstrap_prompt: String,
    item: ItemFormView,
}

#[derive(Template)]
#[template(path = "item_detail.html")]
struct ItemDetailTemplate {
    csrf_token: String,
    page_title: String,
    nav_home_active: bool,
    nav_items_active: bool,
    nav_locations_active: bool,
    nav_trips_active: bool,
    nav_status_active: bool,
    item: ItemDetailView,
    fields: Vec<ItemField>,
    current_location: String,
    has_movements: bool,
    movements: Vec<MovementView>,
    location_options: Vec<LocationOption>,
    has_media: bool,
    media: Vec<MediaView>,
}

#[derive(Template)]
#[template(path = "locations.html")]
struct LocationsTemplate {
    csrf_token: String,
    page_title: &'static str,
    nav_home_active: bool,
    nav_items_active: bool,
    nav_locations_active: bool,
    nav_trips_active: bool,
    nav_status_active: bool,
    has_locations: bool,
    locations: Vec<LocationRow>,
    parent_options: Vec<LocationOption>,
}

#[derive(Template)]
#[template(path = "trips.html")]
struct TripsTemplate {
    csrf_token: String,
    page_title: &'static str,
    nav_home_active: bool,
    nav_items_active: bool,
    nav_locations_active: bool,
    nav_trips_active: bool,
    nav_status_active: bool,
    has_trips: bool,
    trips: Vec<TripRow>,
}

#[derive(Template)]
#[template(path = "trip_detail.html")]
struct TripDetailTemplate {
    csrf_token: String,
    trip_edit_baseline: String,
    page_title: String,
    nav_home_active: bool,
    nav_items_active: bool,
    nav_locations_active: bool,
    nav_trips_active: bool,
    nav_status_active: bool,
    trip: TripDetailView,
    trip_form: TripFormView,
    item_options: Vec<ItemOption>,
    has_trip_items: bool,
    trip_items: Vec<TripItemView>,
}

#[derive(Clone)]
struct LoopbackBoundary {
    authority: String,
    origin: String,
    sessions: OperatorSessions,
}

fn loopback_address(host: &str, port: u16) -> AppResult<(SocketAddr, String)> {
    let (ip, host) = if host.eq_ignore_ascii_case("localhost") {
        (IpAddr::V4(Ipv4Addr::LOCALHOST), "localhost".to_owned())
    } else {
        let host = host
            .strip_prefix('[')
            .and_then(|host| host.strip_suffix(']'))
            .unwrap_or(host);
        let ip = host
            .parse::<IpAddr>()
            .ok()
            .filter(IpAddr::is_loopback)
            .ok_or_else(|| AppError::config("The browser listener requires a loopback address."))?;
        let host = match ip {
            IpAddr::V4(ip) => ip.to_string(),
            IpAddr::V6(ip) => format!("[{ip}]"),
        };
        (ip, host)
    };
    let authority = if port == 80 {
        host
    } else {
        format!("{host}:{port}")
    };
    Ok((SocketAddr::new(ip, port), authority))
}

pub async fn serve(context: AppContext) -> AppResult<()> {
    serve_with_pairing(context, api::PairingRateLimit::default()).await
}

pub async fn serve_with_pairing(
    context: AppContext,
    pairing: api::PairingRateLimit,
) -> AppResult<()> {
    let service = context.service.clone();
    shutdown::supervise(&service, |signal| {
        serve_with_pairing_until_shutdown(context, pairing, signal)
    })
    .await
}

pub(crate) async fn serve_with_pairing_until_shutdown(
    context: AppContext,
    pairing: api::PairingRateLimit,
    signal: shutdown::Shutdown,
) -> AppResult<()> {
    let (bind, authority) = loopback_address(&context.config.host, context.config.port)?;
    let router = loopback_router(context, pairing);
    let listener = TcpListener::bind(bind)
        .await
        .map_err(|error| AppError::io("bind local browser listener", error))?;

    println!("Local UI: http://{authority}");
    println!("Press Ctrl-C to stop the local server.");

    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown::wait(signal))
    .await
    .map_err(|error| AppError::io("run local browser server", error))
}

pub fn external_device_router(context: AppContext, pairing: api::PairingRateLimit) -> Router {
    media_routes(&context)
        .route_layer(middleware::from_fn_with_state(
            context.service.clone(),
            api::require_device,
        ))
        .nest("/api/v1", api::device_router(context, pairing))
        .layer(middleware::from_fn(request_logging_middleware))
}

fn media_routes(context: &AppContext) -> Router {
    Router::new()
        .route("/media/{*path}", get(media_file_handler))
        .with_state(context.service.clone())
}

pub fn loopback_router(context: AppContext, pairing: api::PairingRateLimit) -> Router {
    let Ok((_, authority)) = loopback_address(&context.config.host, context.config.port) else {
        return Router::new().fallback(|| async { StatusCode::FORBIDDEN });
    };
    let boundary = LoopbackBoundary {
        origin: format!("http://{authority}"),
        authority,
        sessions: OperatorSessions::default(),
    };

    let browser = public_browser_routes()
        .merge(
            operator_browser_routes().route_layer(middleware::from_fn(require_operator_form_csrf)),
        )
        .merge(operator_multipart_routes().route_layer(middleware::from_fn(require_operator)));
    browser
        .with_state(WebState {
            context: context.clone(),
            operator_sessions: boundary.sessions.clone(),
        })
        .merge(
            media_routes(&context).route_layer(middleware::from_fn_with_state(
                context.service.clone(),
                require_local_media_access,
            )),
        )
        .nest("/api/v1", api::loopback_router(context, pairing))
        .layer(middleware::from_fn_with_state(boundary, loopback_boundary))
        .layer(middleware::from_fn(browser_error_pages))
        .layer(middleware::from_fn(security_headers))
        .layer(middleware::from_fn(request_logging_middleware))
}

fn public_browser_routes() -> Router<WebState> {
    Router::new()
        .route(
            "/login",
            get(operator_login_page).post(operator_login_handler),
        )
        .route("/assets/app.css", get(stylesheet_handler))
        .route(
            "/assets/item-analysis.js",
            get(item_analysis_script_handler),
        )
}

fn operator_browser_routes() -> Router<WebState> {
    Router::new()
        .route("/logout", post(operator_logout_handler))
        .route("/", get(home_handler))
        .route("/items", get(items_list_handler).post(item_create_handler))
        .route("/items/new", get(item_new_handler))
        .route("/items/{id}", get(item_detail_handler))
        .route("/items/{id}/move", post(item_move_handler))
        .route("/items/{id}/delete", post(item_delete_handler))
        .route(
            "/items/{id}/edit",
            get(item_edit_handler).post(item_update_handler),
        )
        .route(
            "/items/{id}/media/{media_id}/delete",
            post(item_media_delete_handler),
        )
        .route(
            "/locations",
            get(locations_handler).post(location_create_handler),
        )
        .route("/trips", get(trips_handler).post(trip_create_handler))
        .route("/trips/{id}", get(trip_detail_handler))
        .route("/trips/{id}/edit", post(trip_update_handler))
        .route("/trips/{id}/items", post(trip_item_add_handler))
        .route(
            "/trips/{id}/items/{trip_item_id}/edit",
            post(trip_item_update_handler),
        )
        .route(
            "/trips/{id}/items/{trip_item_id}/delete",
            post(trip_item_delete_handler),
        )
        .route("/status", get(status_handler))
        .route(
            "/devices/pairing",
            get(operator_pairing_page).post(operator_pairing_handler),
        )
}

fn operator_multipart_routes() -> Router<WebState> {
    Router::new().route("/items/{id}/media", post(item_media_upload_handler))
}

fn safe_method(method: &Method) -> bool {
    matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}

#[derive(Deserialize)]
struct CsrfForm {
    csrf_token: String,
}

async fn require_operator_form_csrf(request: Request, next: Next) -> Response {
    if safe_method(request.method())
        || request
            .extensions()
            .get::<api::OperatorPrincipal>()
            .is_none()
    {
        return require_operator(request, next).await;
    }
    let Some(token) = request.extensions().get::<CsrfToken>().cloned() else {
        return csrf_denial(&request);
    };
    let (parts, body) = request.into_parts();
    let Ok(bytes) = to_bytes(body, MAX_FORM_BYTES).await else {
        return WebError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "REQUEST_TOO_LARGE",
            "The submitted form is too large.",
        )
        .into_response();
    };
    let mut proof = Request::new(Body::from(bytes.clone()));
    *proof.method_mut() = parts.method.clone();
    *proof.headers_mut() = parts.headers.clone();
    let valid = Form::<CsrfForm>::from_request(proof, &())
        .await
        .is_ok_and(|Form(form)| token.matches(&form.csrf_token));
    let request = Request::from_parts(parts, Body::from(bytes));
    if !valid {
        return csrf_denial(&request);
    }
    require_operator(request, next).await
}

async fn security_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    for (name, value) in [
        (
            "content-security-policy",
            "default-src 'self'; base-uri 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob: data:; media-src 'self' blob:; frame-src 'none'; frame-ancestors 'none'; form-action 'self'; object-src 'none'",
        ),
        ("referrer-policy", "same-origin"),
        ("x-frame-options", "DENY"),
        ("x-content-type-options", "nosniff"),
    ] {
        headers
            .entry(name)
            .or_insert(HeaderValue::from_static(value));
    }
    response
}

async fn require_operator(request: Request, next: Next) -> Response {
    let response = if request
        .extensions()
        .get::<api::OperatorPrincipal>()
        .is_some()
    {
        next.run(request).await
    } else {
        Redirect::to("/login").into_response()
    };
    no_store(response)
}

async fn require_local_media_access(
    state: State<crate::services::WardrobeService>,
    request: Request,
    next: Next,
) -> Response {
    if request.headers().contains_key(header::AUTHORIZATION) {
        return api::require_device(state, request, next).await;
    }
    let browser_navigation = request
        .headers()
        .get(header::ACCEPT)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value.split(',').any(|range| {
                range
                    .split(';')
                    .next()
                    .is_some_and(|media_type| media_type.trim().eq_ignore_ascii_case("text/html"))
            })
        });
    if browser_navigation {
        return require_operator(request, next).await;
    }
    api::require_operator_or_device(state, request, next).await
}

async fn loopback_boundary(
    State(boundary): State<LoopbackBoundary>,
    mut request: Request,
    next: Next,
) -> Response {
    let loopback = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .is_some_and(|ConnectInfo(peer)| peer.ip().is_loopback());
    let original_uri = request
        .extensions()
        .get::<OriginalUri>()
        .map_or(request.uri(), |value| &value.0);
    let valid_host = has_exact_header(request.headers(), header::HOST, &boundary.authority)
        && original_uri
            .authority()
            .is_none_or(|value| value.as_str() == boundary.authority);
    if !loopback || !valid_host {
        return boundary_denial(
            &request,
            "FORBIDDEN",
            "Use the configured local browser address.",
        );
    }

    let operator =
        operator_cookie(request.headers()).and_then(|token| boundary.sessions.authorize(token));
    if !safe_method(request.method()) {
        if (operator.is_some() || original_uri.path() == "/login")
            && !has_exact_header(request.headers(), header::ORIGIN, &boundary.origin)
        {
            return boundary_denial(
                &request,
                "CSRF_INVALID",
                "The request origin does not match the local browser.",
            );
        }
        if let Some(token) = &operator
            && original_uri.path().starts_with("/api/v1/")
            && !header_csrf_matches(request.headers(), token)
        {
            return csrf_denial(&request);
        }
    }

    if let Some(token) = operator {
        request.extensions_mut().insert(api::OperatorPrincipal);
        request.extensions_mut().insert(token);
    } else {
        request.extensions_mut().remove::<api::OperatorPrincipal>();
        request.extensions_mut().remove::<CsrfToken>();
    }
    next.run(request).await
}

fn has_exact_header(headers: &HeaderMap, name: header::HeaderName, expected: &str) -> bool {
    let values = headers.get_all(name);
    let mut values = values.iter();
    values
        .next()
        .is_some_and(|value| value.as_bytes() == expected.as_bytes())
        && values.next().is_none()
}

fn header_csrf_matches(headers: &HeaderMap, token: &CsrfToken) -> bool {
    let mut proofs = headers.get_all("x-csrf-token").iter();
    proofs
        .next()
        .and_then(|value| value.to_str().ok())
        .is_some_and(|proof| token.matches(proof))
        && proofs.next().is_none()
}

fn csrf_denial(request: &Request) -> Response {
    boundary_denial(
        request,
        "CSRF_INVALID",
        "The form token is missing or invalid. Reload the page and try again.",
    )
}

fn boundary_denial(request: &Request, code: &'static str, message: &'static str) -> Response {
    let uri = request
        .extensions()
        .get::<OriginalUri>()
        .map_or(request.uri(), |value| &value.0);
    let response = if uri.path() == "/api/v1" || uri.path().starts_with("/api/v1/") {
        api::forbidden_response(code, message)
    } else if uri.path() == "/media"
        || uri.path().starts_with("/media/")
        || uri.path() == "/assets"
        || uri.path().starts_with("/assets/")
    {
        (StatusCode::FORBIDDEN, message).into_response()
    } else {
        WebError::new(StatusCode::FORBIDDEN, code, message).into_response()
    };
    no_store(response)
}

fn operator_cookie(headers: &HeaderMap) -> Option<&str> {
    browser_cookie_value(headers, OPERATOR_COOKIE)
}

fn browser_cookie_value<'a>(headers: &'a HeaderMap, key: &str) -> Option<&'a str> {
    let mut values = headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|header| header.to_str().ok())
        .flat_map(|header| header.split(';'))
        .filter_map(|cookie| {
            let (name, value) = cookie.trim().split_once('=')?;
            (name == key).then_some(value)
        });
    let token = values.next()?;
    values.next().is_none().then_some(token)
}

#[cfg(test)]
fn router(context: AppContext) -> Router {
    let media = media_routes(&context);
    let sessions = OperatorSessions::default();
    let cookie = sessions.create(None).unwrap();
    let csrf = sessions.authorize(&cookie).unwrap();
    public_browser_routes()
        .merge(operator_browser_routes())
        .merge(operator_multipart_routes())
        .with_state(WebState {
            context,
            operator_sessions: sessions,
        })
        .merge(media)
        .layer(Extension(csrf))
}

fn no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn encode_browser_cookie(name: &str, value: &str, path: &str, max_age: u32) -> HeaderValue {
    // The operator listener is HTTP on loopback. HTTPS is scoped to the separate device router.
    HeaderValue::from_str(&format!(
        "{name}={value}; Path={path}; Max-Age={max_age}; HttpOnly; SameSite=Strict"
    ))
    .expect("generated cookie values contain only ASCII hex")
}

fn render_login(
    sessions: &OperatorSessions,
    replace: Option<&str>,
    status: StatusCode,
    error_message: Option<String>,
) -> WebResult<Response> {
    let (id, csrf) = sessions.create_login(replace)?;
    let request_id = error_message.as_ref().map(|_| next_request_id("http"));
    let html = OperatorLoginTemplate {
        error_message,
        request_id: request_id.clone(),
        csrf_token: csrf.as_str().to_owned(),
    }
    .render()
    .map_err(|_| WebError::internal("html.template"))?;
    let mut response = (status, Html(html)).into_response();
    if let Some(request_id) = request_id {
        response.headers_mut().insert(
            "x-request-id",
            HeaderValue::from_str(&request_id).expect("generated request ID is ASCII"),
        );
        response.extensions_mut().insert(ResponseLogContext {
            error_code: "OPERATOR_CREDENTIAL_INVALID".to_owned(),
            sanitized_cause: None,
        });
    }
    response.headers_mut().insert(
        header::SET_COOKIE,
        encode_browser_cookie(LOGIN_COOKIE, &id, "/login", 600),
    );
    Ok(no_store(response))
}

async fn operator_login_page(
    State(state): State<WebState>,
    headers: HeaderMap,
) -> WebResult<Response> {
    render_login(
        &state.operator_sessions,
        browser_cookie_value(&headers, LOGIN_COOKIE),
        StatusCode::OK,
        None,
    )
}

async fn operator_login_handler(
    State(state): State<WebState>,
    headers: HeaderMap,
    form: Result<Form<OperatorLoginForm>, FormRejection>,
) -> WebResult<Response> {
    let csrf_denial = || {
        WebError::new(
            StatusCode::FORBIDDEN,
            "CSRF_INVALID",
            "The sign-in token is missing or invalid.",
        )
    };
    let Ok(Form(form)) = form else {
        return Err(csrf_denial());
    };
    let verified = browser_cookie_value(&headers, LOGIN_COOKIE)
        .is_some_and(|id| state.operator_sessions.consume_login(id, &form.csrf_token));
    if !verified {
        return Err(csrf_denial());
    }

    let valid = crate::services::operator_login::consume(
        &state.context.layout.database_file,
        &form.credential,
    )
    .await?;
    if !valid {
        return render_login(
            &state.operator_sessions,
            None,
            StatusCode::UNAUTHORIZED,
            Some("The one-time local credential is invalid or expired.".to_string()),
        );
    }

    let token = state.operator_sessions.create(operator_cookie(&headers))?;
    let mut response = Redirect::to("/").into_response();
    response.headers_mut().append(
        header::SET_COOKIE,
        encode_browser_cookie(OPERATOR_COOKIE, &token, "/", 28_800),
    );
    response.headers_mut().append(
        header::SET_COOKIE,
        encode_browser_cookie(LOGIN_COOKIE, "", "/login", 0),
    );
    Ok(no_store(response))
}

async fn operator_logout_handler(
    State(state): State<WebState>,
    request: Request,
) -> impl IntoResponse {
    if let Some(token) = operator_cookie(request.headers()) {
        state.operator_sessions.revoke(token);
    }
    let mut response = Redirect::to("/login").into_response();
    response.headers_mut().insert(
        header::SET_COOKIE,
        encode_browser_cookie(OPERATOR_COOKIE, "", "/", 0),
    );
    no_store(response)
}

#[derive(Template)]
#[template(path = "pairing.html")]
struct OperatorPairingTemplate {
    csrf_token: String,
    code: Option<String>,
    expires_at: Option<String>,
}

#[derive(Deserialize)]
struct OperatorPairingForm {
    requested_device_name: Option<String>,
}

async fn operator_pairing_page(Extension(csrf): Extension<CsrfToken>) -> WebResult<Response> {
    render_pairing(&csrf, None, None)
}

async fn operator_pairing_handler(
    State(state): State<WebState>,
    Extension(csrf): Extension<CsrfToken>,
    Form(form): Form<OperatorPairingForm>,
) -> WebResult<Response> {
    let approval = state
        .context
        .service
        .create_pairing_approval(NewPairingApproval {
            requested_device_name: form.requested_device_name,
        })
        .await?;
    render_pairing(
        &csrf,
        Some(approval.pairing_code),
        Some(approval.expires_at),
    )
}

fn render_pairing(
    csrf: &CsrfToken,
    code: Option<String>,
    expires_at: Option<String>,
) -> WebResult<Response> {
    let html = OperatorPairingTemplate {
        csrf_token: csrf.as_str().to_owned(),
        code,
        expires_at,
    }
    .render()
    .map_err(|_| WebError::internal("html.template"))?;
    Ok(no_store(Html(html).into_response()))
}

fn http_log_labels(request: &Request) -> (&'static str, String) {
    let method = match *request.method() {
        Method::GET => "GET",
        Method::HEAD => "HEAD",
        Method::POST => "POST",
        Method::PUT => "PUT",
        Method::PATCH => "PATCH",
        Method::DELETE => "DELETE",
        Method::OPTIONS => "OPTIONS",
        _ => "OTHER",
    };
    let path = request
        .extensions()
        .get::<MatchedPath>()
        .map(MatchedPath::as_str)
        .unwrap_or("unmatched")
        .to_owned();
    (method, path)
}

async fn request_logging_middleware(request: Request, next: Next) -> impl IntoResponse {
    let surface = if request.uri().path().starts_with("/api/v1") {
        "api"
    } else {
        "web"
    };
    let (method, path) = http_log_labels(&request);
    let start = Instant::now();

    let mut response = with_transport_surface(surface, next.run(request)).await;
    let duration_ms = start.elapsed().as_millis() as u64;
    let request_id = response
        .headers()
        .get("x-request-id")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
        .unwrap_or_else(|| next_request_id("http"));

    if let Ok(header_value) = HeaderValue::from_str(&request_id) {
        response.headers_mut().insert("x-request-id", header_value);
    }

    let error_context = response.extensions().get::<ResponseLogContext>().cloned();

    log_operation(
        if response.status().as_u16() >= 400 {
            LogLevel::Warn
        } else {
            LogLevel::Info
        },
        "http.request",
        "HTTP request completed",
        serde_json::json!({
            "surface": surface,
            "request_id": request_id,
            "method": method,
            "path": path,
            "status": response.status().as_u16(),
            "duration_ms": duration_ms,
            "error_code": error_context.as_ref().map(|context| context.error_code.as_str()),
            "sanitized_cause": error_context.as_ref().and_then(|context| context.sanitized_cause.as_deref()),
        }),
    );

    response
}

async fn home_handler(State(state): State<WebState>) -> WebResult<Html<String>> {
    let health = state.context.service.health().await?;
    let recent_items = state.context.service.list_items().await?;
    let recent_locations = state.context.service.list_locations().await?;
    let recent_trips = state.context.service.list_trips().await?;
    let all_items = state.context.service.list_items().await?;

    let template = HomeTemplate {
        page_title: "Dashboard",
        nav_home_active: true,
        nav_items_active: false,
        nav_locations_active: false,
        nav_trips_active: false,
        nav_status_active: false,
        stats: vec![
            StatCard {
                label: "Items",
                value: health.item_count.to_string(),
                detail: "Tracked wardrobe pieces".to_string(),
            },
            StatCard {
                label: "Locations",
                value: health.location_count.to_string(),
                detail: "Storage places and containers".to_string(),
            },
            StatCard {
                label: "Trips",
                value: health.trip_count.to_string(),
                detail: "Packing plans in the database".to_string(),
            },
        ],
        has_recent_items: !recent_items.is_empty(),
        has_recent_locations: !recent_locations.is_empty(),
        has_recent_trips: !recent_trips.is_empty(),
        recent_items: recent_items
            .into_iter()
            .rev()
            .take(5)
            .map(item_entry)
            .collect(),
        recent_locations: recent_locations
            .into_iter()
            .rev()
            .take(5)
            .map(location_entry)
            .collect(),
        recent_trips: recent_trips
            .into_iter()
            .rev()
            .take(5)
            .map(trip_entry)
            .collect(),
        category_summaries: summarize_optional_field(
            &all_items,
            |item| item.category.as_deref(),
            "No category",
        ),
        status_summaries: summarize_optional_field(
            &all_items,
            |item| item.status.as_deref(),
            "No status",
        ),
    };

    render_template(&template)
}

async fn items_list_handler(
    Query(query): Query<ItemFilterQuery>,
    State(state): State<WebState>,
) -> WebResult<Html<String>> {
    let locations = state.context.service.list_locations().await?;
    let items = state
        .context
        .service
        .list_items_filtered(ItemFilter {
            query: query.q.clone(),
            category: query.category.clone(),
            brand: query.brand.clone(),
            season: query.season.clone(),
            current_location_id: optional_form_reference(query.current_location_id.clone()),
            status: query.status.clone(),
        })
        .await?;

    let template = ItemsTemplate {
        page_title: "Items",
        nav_home_active: false,
        nav_items_active: true,
        nav_locations_active: false,
        nav_trips_active: false,
        nav_status_active: false,
        has_items: !items.is_empty(),
        items: items
            .into_iter()
            .map(|item| ListEntry {
                title: item.name,
                subtitle: join_optional_parts([
                    item.category.as_deref(),
                    item.brand.as_deref(),
                    item.size.as_deref(),
                ]),
                meta: format!("/items/{}", item.id),
            })
            .collect(),
        filters: query,
        location_options: location_options(&locations),
    };

    render_template(&template)
}

async fn item_new_handler(
    State(state): State<WebState>,
    Extension(csrf): Extension<CsrfToken>,
) -> WebResult<Html<String>> {
    let template = ItemFormTemplate {
        csrf_token: csrf.as_str().to_owned(),
        edit_baseline: None,
        page_title: "New Item",
        nav_home_active: false,
        nav_items_active: true,
        nav_locations_active: false,
        nav_trips_active: false,
        nav_status_active: false,
        heading: "Create Item",
        submit_label: "Create item",
        action_url: "/items".to_string(),
        analysis_api_url: "/api/v1/items/analyze-photo".to_string(),
        suggestion_import_api_url: "/api/v1/items/import-suggestion".to_string(),
        suggestion_format: state.context.service.item_suggestion_format().to_string(),
        suggestion_bootstrap_prompt: state
            .context
            .service
            .item_suggestion_bootstrap_prompt()
            .to_string(),
        item: empty_item_form(),
    };

    render_template(&template)
}

async fn item_create_handler(
    State(state): State<WebState>,
    Form(form): Form<ItemFormData>,
) -> WebResult<Redirect> {
    let item = state
        .context
        .service
        .create_item(new_item_from_form(form)?)
        .await?;

    Ok(Redirect::to(&format!("/items/{}", item.id)))
}

async fn item_detail_handler(
    State(state): State<WebState>,
    Extension(csrf): Extension<CsrfToken>,
    Path(id): Path<String>,
) -> WebResult<Html<String>> {
    let item = state
        .context
        .service
        .get_item(&id)
        .await?
        .ok_or(ITEM_MISSING)?;
    let media = state.context.service.list_item_media(&id).await?;
    let locations = state.context.service.list_locations().await?;
    let movements = state.context.service.get_item_movements(&id).await?;
    let location_paths = build_location_path_map(&locations);

    let template = ItemDetailTemplate {
        csrf_token: csrf.as_str().to_owned(),
        page_title: format!("Item · {}", item.name),
        nav_home_active: false,
        nav_items_active: true,
        nav_locations_active: false,
        nav_trips_active: false,
        nav_status_active: false,
        item: ItemDetailView {
            id: item.id.clone(),
            name: item.name.clone(),
            edit_url: format!("/items/{}/edit", item.id),
            delete_url: format!("/items/{}/delete", item.id),
            upload_url: format!("/items/{}/media", item.id),
            move_url: format!("/items/{}/move", item.id),
        },
        fields: item_fields(&item),
        current_location: item
            .current_location_id
            .as_deref()
            .and_then(|location_id| location_paths.get(location_id).cloned())
            .unwrap_or_else(|| "Not assigned".to_string()),
        has_movements: !movements.is_empty(),
        movements: movements
            .into_iter()
            .map(|movement| movement_view(movement, &location_paths))
            .collect(),
        location_options: location_options(&locations),
        has_media: !media.is_empty(),
        media: media.into_iter().map(media_view).collect(),
    };

    render_template(&template)
}

async fn item_edit_handler(
    State(state): State<WebState>,
    Extension(csrf): Extension<CsrfToken>,
    Path(id): Path<String>,
) -> WebResult<Html<String>> {
    let item = state
        .context
        .service
        .get_item(&id)
        .await?
        .ok_or(ITEM_MISSING)?;

    let view = item_form_view(&item);
    let template = ItemFormTemplate {
        csrf_token: csrf.as_str().to_owned(),
        edit_baseline: Some(encode_edit_baseline(&view)?),
        page_title: "Edit Item",
        nav_home_active: false,
        nav_items_active: true,
        nav_locations_active: false,
        nav_trips_active: false,
        nav_status_active: false,
        heading: "Edit Item",
        submit_label: "Save changes",
        action_url: format!("/items/{}/edit", item.id),
        analysis_api_url: "/api/v1/items/analyze-photo".to_string(),
        suggestion_import_api_url: "/api/v1/items/import-suggestion".to_string(),
        suggestion_format: state.context.service.item_suggestion_format().to_string(),
        suggestion_bootstrap_prompt: state
            .context
            .service
            .item_suggestion_bootstrap_prompt()
            .to_string(),
        item: view,
    };

    render_template(&template)
}

async fn item_update_handler(
    State(state): State<WebState>,
    Path(id): Path<String>,
    Form(form): Form<ItemFormData>,
) -> WebResult<Redirect> {
    state
        .context
        .service
        .patch_item(&id, patch_item_from_form(form)?)
        .await?;

    Ok(Redirect::to(&format!("/items/{id}")))
}

async fn item_media_upload_handler(
    State(state): State<WebState>,
    Path(id): Path<String>,
    Extension(csrf): Extension<CsrfToken>,
    request: Request,
) -> WebResult<Redirect> {
    let service = &state.context.service;
    if service.get_item(&id).await?.is_none() {
        return Err(ITEM_MISSING.into());
    }
    let storage = MediaStorage::new(state.context.layout.root.clone());
    let verify = |value: &str| csrf.matches(value);
    let upload = media_transport::item_upload(request, &storage, &id, Some(&verify)).await?;
    service
        .attach_staged_media(&id, upload.files, upload.caption)
        .await?;
    Ok(Redirect::to(&format!("/items/{id}")))
}

async fn item_media_delete_handler(
    State(state): State<WebState>,
    Path((id, media_id)): Path<(String, String)>,
) -> WebResult<Redirect> {
    state
        .context
        .service
        .delete_item_media(&id, &media_id)
        .await?;

    Ok(Redirect::to(&format!("/items/{id}")))
}

async fn item_delete_handler(
    State(state): State<WebState>,
    Path(id): Path<String>,
) -> WebResult<Redirect> {
    state.context.service.delete_item(&id).await?;

    Ok(Redirect::to("/items"))
}

async fn item_move_handler(
    State(state): State<WebState>,
    Path(id): Path<String>,
    Form(form): Form<MoveItemFormData>,
) -> WebResult<Redirect> {
    state
        .context
        .service
        .move_item(
            &id,
            crate::domain::MoveItemInput {
                to_location_id: optional_form_reference(form.to_location_id),
                reason: form.reason,
                notes: form.notes,
            },
        )
        .await?;

    Ok(Redirect::to(&format!("/items/{id}")))
}

async fn locations_handler(
    State(state): State<WebState>,
    Extension(csrf): Extension<CsrfToken>,
) -> WebResult<Html<String>> {
    let locations = state.context.service.list_locations().await?;
    let location_paths = build_location_path_map(&locations);

    let template = LocationsTemplate {
        csrf_token: csrf.as_str().to_owned(),
        page_title: "Locations",
        nav_home_active: false,
        nav_items_active: false,
        nav_locations_active: true,
        nav_trips_active: false,
        nav_status_active: false,
        has_locations: !locations.is_empty(),
        locations: locations
            .iter()
            .map(|location| LocationRow {
                id: location.id.clone(),
                path: location_paths
                    .get(&location.id)
                    .cloned()
                    .unwrap_or_else(|| location.name.clone()),
                location_type: location.location_type.clone(),
                parent: location
                    .parent_id
                    .as_deref()
                    .and_then(|parent_id| location_paths.get(parent_id).cloned())
                    .unwrap_or_else(|| "Top-level".to_string()),
            })
            .collect(),
        parent_options: location_options(&locations),
    };

    render_template(&template)
}

async fn location_create_handler(
    State(state): State<WebState>,
    Form(form): Form<LocationFormData>,
) -> WebResult<Redirect> {
    state
        .context
        .service
        .create_location(NewLocation {
            name: form.name.unwrap_or_default(),
            location_type: form.location_type.unwrap_or_default(),
            parent_id: optional_form_reference(form.parent_id),
            notes: form.notes,
        })
        .await?;

    Ok(Redirect::to("/locations"))
}

async fn trips_handler(
    State(state): State<WebState>,
    Extension(csrf): Extension<CsrfToken>,
) -> WebResult<Html<String>> {
    let trips = state.context.service.list_trips().await?;

    let template = TripsTemplate {
        csrf_token: csrf.as_str().to_owned(),
        page_title: "Trips",
        nav_home_active: false,
        nav_items_active: false,
        nav_locations_active: false,
        nav_trips_active: true,
        nav_status_active: false,
        has_trips: !trips.is_empty(),
        trips: trips
            .into_iter()
            .map(|trip| TripRow {
                id: trip.id.clone(),
                name: trip.name,
                destination: trip
                    .destination
                    .unwrap_or_else(|| "No destination set".to_string()),
                date_range: join_optional_parts([
                    trip.start_date.as_deref(),
                    trip.end_date.as_deref(),
                ]),
            })
            .collect(),
    };

    render_template(&template)
}

async fn trip_create_handler(
    State(state): State<WebState>,
    Form(form): Form<TripFormData>,
) -> WebResult<Redirect> {
    let trip = state
        .context
        .service
        .create_trip(NewTrip {
            name: form
                .name
                .ok_or_else(|| AppError::invalid_field("name", "A trip name is required"))?,
            destination: form.destination,
            start_date: form.start_date,
            end_date: form.end_date,
            trip_type: form.trip_type,
            luggage_type: form.luggage_type,
            notes: form.notes,
        })
        .await?;

    Ok(Redirect::to(&format!("/trips/{}", trip.id)))
}

async fn trip_detail_handler(
    State(state): State<WebState>,
    Extension(csrf): Extension<CsrfToken>,
    Path(id): Path<String>,
) -> WebResult<Html<String>> {
    let trip = state
        .context
        .service
        .get_trip(&id)
        .await?
        .ok_or(TRIP_MISSING)?;
    let items = state.context.service.list_items().await?;
    let trip_items = state.context.service.list_trip_items(&id).await?;

    let form = trip_form_view(&trip);
    let template = TripDetailTemplate {
        csrf_token: csrf.as_str().to_owned(),
        trip_edit_baseline: encode_edit_baseline(&form)?,
        page_title: format!("Trip · {}", trip.name),
        nav_home_active: false,
        nav_items_active: false,
        nav_locations_active: false,
        nav_trips_active: true,
        nav_status_active: false,
        trip: TripDetailView {
            id: trip.id.clone(),
            name: trip.name.clone(),
        },
        trip_form: form,
        item_options: items
            .into_iter()
            .map(|item| ItemOption {
                id: item.id.clone(),
                label: format!("{} ({})", item.name, item.id),
            })
            .collect(),
        has_trip_items: !trip_items.is_empty(),
        trip_items: trip_items
            .into_iter()
            .map(|trip_item| {
                let form = TripItemEditFields {
                    planned_day: trip_item.planned_day.unwrap_or_default(),
                    status: trip_item.status.unwrap_or_default(),
                    notes: trip_item.notes.unwrap_or_default(),
                };
                Ok(TripItemView {
                    edit_baseline: encode_edit_baseline(&form)?,
                    form,
                    id: trip_item.id.clone(),
                    item_name: trip_item.item_name.unwrap_or(trip_item.item_id),
                    update_url: format!("/trips/{}/items/{}/edit", id, trip_item.id),
                    delete_url: format!("/trips/{}/items/{}/delete", id, trip_item.id),
                })
            })
            .collect::<Result<_, WebError>>()?,
    };

    render_template(&template)
}

async fn trip_update_handler(
    State(state): State<WebState>,
    Path(id): Path<String>,
    Form(form): Form<TripFormData>,
) -> WebResult<Redirect> {
    let baseline: Option<TripFormView> = decode_edit_baseline(form.edit_baseline.as_deref())?;
    let fields = baseline.as_ref();
    state
        .context
        .service
        .patch_trip(
            &id,
            PatchTripRequest {
                name: changed_form_value(form.name, fields.map(|v| v.name.as_str())),
                destination: changed_text(form.destination, fields.map(|v| v.destination.as_str())),
                start_date: changed_text(form.start_date, fields.map(|v| v.start_date.as_str())),
                end_date: changed_text(form.end_date, fields.map(|v| v.end_date.as_str())),
                trip_type: changed_text(form.trip_type, fields.map(|v| v.trip_type.as_str())),
                luggage_type: changed_text(
                    form.luggage_type,
                    fields.map(|v| v.luggage_type.as_str()),
                ),
                notes: changed_text(form.notes, fields.map(|v| v.notes.as_str())),
            },
        )
        .await?;

    Ok(Redirect::to(&format!("/trips/{id}")))
}

async fn trip_item_add_handler(
    State(state): State<WebState>,
    Path(id): Path<String>,
    Form(form): Form<TripItemFormData>,
) -> WebResult<Redirect> {
    state
        .context
        .service
        .add_trip_item(
            &id,
            NewTripItem {
                item_id: form
                    .item_id
                    .ok_or_else(|| AppError::invalid_field("item_id", "Choose an item"))?,
                planned_day: form.planned_day,
                status: form.status,
                notes: form.notes,
            },
        )
        .await?;

    Ok(Redirect::to(&format!("/trips/{id}")))
}

async fn trip_item_update_handler(
    State(state): State<WebState>,
    Path((id, trip_item_id)): Path<(String, String)>,
    Form(form): Form<TripItemUpdateFormData>,
) -> WebResult<Redirect> {
    let baseline: Option<TripItemEditFields> = decode_edit_baseline(form.edit_baseline.as_deref())?;
    let fields = baseline.as_ref();
    state
        .context
        .service
        .patch_trip_item(
            &id,
            &trip_item_id,
            PatchTripItemRequest {
                planned_day: changed_text(form.planned_day, fields.map(|v| v.planned_day.as_str())),
                status: changed_text(form.status, fields.map(|v| v.status.as_str())),
                notes: changed_text(form.notes, fields.map(|v| v.notes.as_str())),
            },
        )
        .await?;

    Ok(Redirect::to(&format!("/trips/{id}")))
}

async fn trip_item_delete_handler(
    State(state): State<WebState>,
    Path((id, trip_item_id)): Path<(String, String)>,
) -> WebResult<Redirect> {
    state
        .context
        .service
        .remove_trip_item(&id, &trip_item_id)
        .await?;

    Ok(Redirect::to(&format!("/trips/{id}")))
}

async fn status_handler(State(state): State<WebState>) -> WebResult<Html<String>> {
    let health = state.context.service.health().await?;
    let template = StatusTemplate {
        page_title: "System Status",
        nav_home_active: false,
        nav_items_active: false,
        nav_locations_active: false,
        nav_trips_active: false,
        nav_status_active: true,
        health,
    };

    render_template(&template)
}

async fn stylesheet_handler() -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
        include_str!("../../assets/app.css"),
    )
}

async fn item_analysis_script_handler() -> impl IntoResponse {
    (
        [(
            header::CONTENT_TYPE,
            "application/javascript; charset=utf-8",
        )],
        include_str!("../../assets/item-analysis.js"),
    )
}

async fn media_file_handler(
    State(service): State<crate::services::WardrobeService>,
    Path(path): Path<String>,
    headers: HeaderMap,
) -> Response {
    let file = match service.open_verified_media(&format!("media/{path}")).await {
        Ok(file) => file,
        Err(error) => return api::media_error_response(error),
    };
    match media_transport::download(file, &headers).await {
        Ok(response) => response,
        Err(error) => api::media_error_response(error),
    }
}

fn render_template<T: Template>(template: &T) -> WebResult<Html<String>> {
    template
        .render()
        .map(Html)
        .map_err(|_| WebError::internal("html.template"))
}

fn item_entry(item: Item) -> ListEntry {
    ListEntry {
        title: item.name,
        subtitle: join_optional_parts([
            item.category.as_deref(),
            item.brand.as_deref(),
            item.size.as_deref(),
        ]),
        meta: item
            .status
            .unwrap_or_else(|| "No status set yet".to_string()),
    }
}

fn location_entry(location: Location) -> ListEntry {
    ListEntry {
        title: location.name,
        subtitle: location.location_type,
        meta: match location.parent_id {
            Some(parent_id) => format!("Nested under {parent_id}"),
            None => "Top-level location".to_string(),
        },
    }
}

fn trip_entry(trip: Trip) -> ListEntry {
    ListEntry {
        title: trip.name,
        subtitle: join_optional_parts([trip.destination.as_deref(), trip.trip_type.as_deref()]),
        meta: join_optional_parts([trip.start_date.as_deref(), trip.end_date.as_deref()]),
    }
}

fn item_fields(item: &Item) -> Vec<ItemField> {
    vec![
        field("Category", item.category.as_deref()),
        field("Subcategory", item.subcategory.as_deref()),
        field("Brand", item.brand.as_deref()),
        field("Size", item.size.as_deref()),
        field("Primary color", item.color_primary.as_deref()),
        field("Secondary color", item.color_secondary.as_deref()),
        field("Material", item.material.as_deref()),
        field("Season", item.season.as_deref()),
        ItemField {
            label: "Usage contexts",
            value: join_string_list(&item.usage_contexts),
        },
        field("Formality", item.formality.as_deref()),
        field("Status", item.status.as_deref()),
        field("Lifecycle state", item.lifecycle_state.as_deref()),
        field("Remembered last use", item.remembered_last_used.as_deref()),
        ItemField {
            label: "Recorded use dates",
            value: join_string_list(&item.recorded_use_dates),
        },
        field("Last used on", item.last_used_on.as_deref()),
        ItemField {
            label: "Wear count",
            value: item.wear_count.to_string(),
        },
        ItemField {
            label: "Purchase price",
            value: item
                .purchase_price
                .map(|value| format!("{value:.2}"))
                .unwrap_or_else(|| "Not set".to_string()),
        },
        ItemField {
            label: "Cost per wear",
            value: item
                .cost_per_wear
                .map(|value| format!("{value:.2}"))
                .unwrap_or_else(|| "Not available".to_string()),
        },
        field("Production date", item.production_date.as_deref()),
        field("Acquired on", item.acquired_on.as_deref()),
        field("Acquisition source", item.acquisition_source.as_deref()),
        field("Provenance", item.provenance_type.as_deref()),
        field("Care instructions", item.care_instructions.as_deref()),
        field("Last cleaned", item.last_cleaned_on.as_deref()),
        field("Last repaired", item.last_repaired_on.as_deref()),
        ItemField {
            label: "Needs repair",
            value: if item.needs_repair { "Yes" } else { "No" }.to_string(),
        },
        field("Condition level", item.condition_level.as_deref()),
        ItemField {
            label: "Condition issues",
            value: join_string_list(&item.condition_issues),
        },
        field("Fit notes", item.fit_notes.as_deref()),
        field("Alteration notes", item.alteration_notes.as_deref()),
        field("Notes", item.notes.as_deref()),
        ItemField {
            label: "Created",
            value: item.created_at.clone(),
        },
        ItemField {
            label: "Updated",
            value: item.updated_at.clone(),
        },
    ]
}

fn field(label: &'static str, value: Option<&str>) -> ItemField {
    ItemField {
        label,
        value: value
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or("Not set")
            .to_string(),
    }
}

fn item_form_view(item: &Item) -> ItemFormView {
    ItemFormView {
        name: item.name.clone(),
        category: item.category.clone().unwrap_or_default(),
        subcategory: item.subcategory.clone().unwrap_or_default(),
        brand: item.brand.clone().unwrap_or_default(),
        size: item.size.clone().unwrap_or_default(),
        color_primary: item.color_primary.clone().unwrap_or_default(),
        color_secondary: item.color_secondary.clone().unwrap_or_default(),
        material: item.material.clone().unwrap_or_default(),
        season: item.season.clone().unwrap_or_default(),
        usage_contexts: item.usage_contexts.join(", "),
        formality: item.formality.clone().unwrap_or_default(),
        status: item.status.clone().unwrap_or_default(),
        lifecycle_state: item.lifecycle_state.clone().unwrap_or_default(),
        remembered_last_used: item.remembered_last_used.clone().unwrap_or_default(),
        recorded_use_dates: item.recorded_use_dates.join(", "),
        production_date: item.production_date.clone().unwrap_or_default(),
        acquired_on: rendered_date_value(item.acquired_on.as_deref().unwrap_or_default())
            .to_owned(),
        purchase_price: item
            .purchase_price
            .map(|value| format!("{value:.2}"))
            .unwrap_or_default(),
        acquisition_source: item.acquisition_source.clone().unwrap_or_default(),
        provenance_type: item.provenance_type.clone().unwrap_or_default(),
        care_instructions: item.care_instructions.clone().unwrap_or_default(),
        last_cleaned_on: rendered_date_value(item.last_cleaned_on.as_deref().unwrap_or_default())
            .to_owned(),
        last_repaired_on: rendered_date_value(item.last_repaired_on.as_deref().unwrap_or_default())
            .to_owned(),
        needs_repair: item.needs_repair,
        condition_level: item.condition_level.clone().unwrap_or_default(),
        condition_issues: item.condition_issues.join(", "),
        fit_notes: item.fit_notes.clone().unwrap_or_default(),
        alteration_notes: item.alteration_notes.clone().unwrap_or_default(),
        notes: item.notes.clone().unwrap_or_default(),
    }
}

fn location_options(locations: &[Location]) -> Vec<LocationOption> {
    let paths = build_location_path_map(locations);
    locations
        .iter()
        .map(|location| LocationOption {
            id: location.id.clone(),
            label: paths
                .get(&location.id)
                .cloned()
                .unwrap_or_else(|| location.name.clone()),
        })
        .collect()
}

fn build_location_path_map(locations: &[Location]) -> HashMap<String, String> {
    let by_id: HashMap<&str, &Location> = locations
        .iter()
        .map(|location| (location.id.as_str(), location))
        .collect();
    let mut cache = HashMap::new();

    for location in locations {
        let path = build_location_path(
            location.id.as_str(),
            &by_id,
            &mut cache,
            &mut HashSet::new(),
        );
        cache.insert(location.id.clone(), path);
    }

    cache
}

fn build_location_path(
    location_id: &str,
    by_id: &HashMap<&str, &Location>,
    cache: &mut HashMap<String, String>,
    visiting: &mut HashSet<String>,
) -> String {
    if let Some(existing) = cache.get(location_id) {
        return existing.clone();
    }

    if !visiting.insert(location_id.to_string()) {
        return location_id.to_string();
    }

    let Some(location) = by_id.get(location_id).copied() else {
        return location_id.to_string();
    };

    let path = match location.parent_id.as_deref() {
        Some(parent_id) => {
            let parent_path = build_location_path(parent_id, by_id, cache, visiting);
            format!("{parent_path} > {}", location.name)
        }
        None => location.name.clone(),
    };

    visiting.remove(location_id);
    cache.insert(location_id.to_string(), path.clone());
    path
}

fn movement_view(movement: Movement, location_paths: &HashMap<String, String>) -> MovementView {
    MovementView {
        moved_at: movement.moved_at,
        from_location: movement
            .from_location_id
            .as_deref()
            .and_then(|id| location_paths.get(id).cloned())
            .unwrap_or_else(|| "Unassigned".to_string()),
        to_location: movement
            .to_location_id
            .as_deref()
            .and_then(|id| location_paths.get(id).cloned())
            .unwrap_or_else(|| "Unassigned".to_string()),
        reason: movement
            .reason
            .unwrap_or_else(|| "No reason recorded".to_string()),
        notes: movement.notes.unwrap_or_default(),
    }
}

fn summarize_optional_field(
    items: &[Item],
    accessor: impl Fn(&Item) -> Option<&str>,
    fallback: &str,
) -> Vec<FilterSummary> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for item in items {
        let key = accessor(item)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(fallback)
            .to_string();
        *counts.entry(key).or_insert(0) += 1;
    }

    let mut rows: Vec<FilterSummary> = counts
        .into_iter()
        .map(|(title, count)| FilterSummary {
            title,
            value: count.to_string(),
        })
        .collect();
    rows.sort_by(|left, right| {
        right
            .value
            .cmp(&left.value)
            .then_with(|| left.title.cmp(&right.title))
    });
    rows.truncate(5);
    rows
}

fn empty_item_form() -> ItemFormView {
    ItemFormView {
        name: String::new(),
        category: String::new(),
        subcategory: String::new(),
        brand: String::new(),
        size: String::new(),
        color_primary: String::new(),
        color_secondary: String::new(),
        material: String::new(),
        season: String::new(),
        usage_contexts: String::new(),
        formality: String::new(),
        status: String::new(),
        lifecycle_state: String::new(),
        remembered_last_used: String::new(),
        recorded_use_dates: String::new(),
        production_date: String::new(),
        acquired_on: String::new(),
        purchase_price: String::new(),
        acquisition_source: String::new(),
        provenance_type: String::new(),
        care_instructions: String::new(),
        last_cleaned_on: String::new(),
        last_repaired_on: String::new(),
        needs_repair: false,
        condition_level: String::new(),
        condition_issues: String::new(),
        fit_notes: String::new(),
        alteration_notes: String::new(),
        notes: String::new(),
    }
}

fn optional_form_reference(value: Option<String>) -> Option<String> {
    // A native select posts its empty option as an empty string.
    value.filter(|value| !value.is_empty())
}

fn new_item_from_form(form: ItemFormData) -> AppResult<NewItem> {
    Ok(NewItem {
        name: form
            .name
            .ok_or_else(|| AppError::invalid_field("name", "An item name is required"))?,
        category: form.category,
        subcategory: form.subcategory,
        brand: form.brand,
        size: form.size,
        color_primary: form.color_primary,
        color_secondary: form.color_secondary,
        material: form.material,
        season: form.season,
        usage_contexts: split_form_list(form.usage_contexts),
        formality: form.formality,
        status: form.status,
        lifecycle_state: form.lifecycle_state,
        current_location_id: optional_form_reference(form.current_location_id),
        remembered_last_used: form.remembered_last_used,
        recorded_use_dates: split_form_list(form.recorded_use_dates),
        production_date: form.production_date,
        acquired_on: form.acquired_on,
        purchase_price: parse_optional_price(form.purchase_price)?,
        acquisition_source: form.acquisition_source,
        provenance_type: form.provenance_type,
        care_instructions: form.care_instructions,
        last_cleaned_on: form.last_cleaned_on,
        last_repaired_on: form.last_repaired_on,
        needs_repair: form.needs_repair.is_some(),
        condition_level: form.condition_level,
        condition_issues: split_form_list(form.condition_issues),
        fit_notes: form.fit_notes,
        alteration_notes: form.alteration_notes,
        notes: form.notes,
    })
}

fn patch_item_from_form(form: ItemFormData) -> AppResult<PatchItemRequest> {
    let baseline: Option<ItemFormView> = decode_edit_baseline(form.edit_baseline.as_deref())?;
    let baseline = baseline.as_ref();
    let needs_repair = match (
        form.needs_repair.as_deref(),
        form.needs_repair_present.as_deref(),
    ) {
        (Some("on" | "1" | "true"), _) => Some(true),
        (Some("off" | "0" | "false" | ""), _) | (None, Some("1")) => Some(false),
        (None, None) => None,
        _ => {
            return Err(AppError::invalid_field(
                "needs_repair",
                "Use a checked or unchecked value",
            ));
        }
    };
    let purchase_price = changed_price(
        form.purchase_price,
        baseline.map(|field| field.purchase_price.as_str()),
    )?;
    Ok(PatchItemRequest {
        name: changed_form_value(form.name, baseline.map(|field| field.name.as_str())),
        category: changed_text(form.category, baseline.map(|field| field.category.as_str())),
        subcategory: changed_text(
            form.subcategory,
            baseline.map(|field| field.subcategory.as_str()),
        ),
        brand: changed_text(form.brand, baseline.map(|field| field.brand.as_str())),
        size: changed_text(form.size, baseline.map(|field| field.size.as_str())),
        color_primary: changed_text(
            form.color_primary,
            baseline.map(|field| field.color_primary.as_str()),
        ),
        color_secondary: changed_text(
            form.color_secondary,
            baseline.map(|field| field.color_secondary.as_str()),
        ),
        material: changed_text(form.material, baseline.map(|field| field.material.as_str())),
        season: changed_text(form.season, baseline.map(|field| field.season.as_str())),
        formality: changed_text(
            form.formality,
            baseline.map(|field| field.formality.as_str()),
        ),
        status: changed_text(form.status, baseline.map(|field| field.status.as_str())),
        lifecycle_state: changed_text(
            form.lifecycle_state,
            baseline.map(|field| field.lifecycle_state.as_str()),
        ),
        remembered_last_used: changed_text(
            form.remembered_last_used,
            baseline.map(|field| field.remembered_last_used.as_str()),
        ),
        production_date: changed_text(
            form.production_date,
            baseline.map(|field| field.production_date.as_str()),
        ),
        acquired_on: changed_text(
            form.acquired_on,
            baseline.map(|field| rendered_date_value(&field.acquired_on)),
        ),
        acquisition_source: changed_text(
            form.acquisition_source,
            baseline.map(|field| field.acquisition_source.as_str()),
        ),
        provenance_type: changed_text(
            form.provenance_type,
            baseline.map(|field| field.provenance_type.as_str()),
        ),
        care_instructions: changed_text(
            form.care_instructions,
            baseline.map(|field| field.care_instructions.as_str()),
        ),
        last_cleaned_on: changed_text(
            form.last_cleaned_on,
            baseline.map(|field| rendered_date_value(&field.last_cleaned_on)),
        ),
        last_repaired_on: changed_text(
            form.last_repaired_on,
            baseline.map(|field| rendered_date_value(&field.last_repaired_on)),
        ),
        condition_level: changed_text(
            form.condition_level,
            baseline.map(|field| field.condition_level.as_str()),
        ),
        fit_notes: changed_text(
            form.fit_notes,
            baseline.map(|field| field.fit_notes.as_str()),
        ),
        alteration_notes: changed_text(
            form.alteration_notes,
            baseline.map(|field| field.alteration_notes.as_str()),
        ),
        notes: changed_text(form.notes, baseline.map(|field| field.notes.as_str())),
        usage_contexts: changed_form_value(
            form.usage_contexts,
            baseline.map(|field| field.usage_contexts.as_str()),
        )
        .map(|value| split_form_list(Some(value))),
        recorded_use_dates: changed_form_value(
            form.recorded_use_dates,
            baseline.map(|field| field.recorded_use_dates.as_str()),
        )
        .map(|value| split_form_list(Some(value))),
        condition_issues: changed_form_value(
            form.condition_issues,
            baseline.map(|field| field.condition_issues.as_str()),
        )
        .map(|value| split_form_list(Some(value))),
        current_location_id: changed_text(form.current_location_id, None),
        needs_repair: needs_repair
            .filter(|value| baseline.is_none_or(|field| field.needs_repair != *value)),
        purchase_price,
    })
}

fn encode_edit_baseline<T: Serialize>(baseline: &T) -> WebResult<String> {
    serde_json::to_string(baseline).map_err(|_| WebError::internal("html.edit_baseline"))
}

fn decode_edit_baseline<T: DeserializeOwned>(input: Option<&str>) -> AppResult<Option<T>> {
    input
        .map(serde_json::from_str)
        .transpose()
        .map_err(|_| AppError::invalid_field("edit_baseline", "Reload the edit form before saving"))
}

fn changed_form_value(submitted: Option<String>, baseline: Option<&str>) -> Option<String> {
    submitted.filter(|value| {
        baseline.is_none_or(|original| {
            value != original
                && (!value.contains('\r') && !original.contains('\r')
                    || normalized_form_newlines(value) != normalized_form_newlines(original))
        })
    })
}

fn normalized_form_newlines(value: &str) -> String {
    value.replace("\r\n", "\n").replace('\r', "\n")
}

fn changed_price(submitted: Option<String>, baseline: Option<&str>) -> AppResult<Change<f64>> {
    let Some(value) = changed_form_value(submitted, baseline) else {
        return Ok(Change::Missing);
    };
    let price = parse_optional_price(Some(value))?;
    if let Some(baseline) = baseline
        && price == parse_optional_price(Some(baseline.to_owned()))?
    {
        return Ok(Change::Missing);
    }
    Ok(price.map_or(Change::Clear, Change::Set))
}

fn rendered_date_value(value: &str) -> &str {
    // Invalid legacy dates display as empty in an HTML date input.
    if crate::services::is_valid_iso_date(value) {
        value
    } else {
        ""
    }
}

fn changed_text(submitted: Option<String>, baseline: Option<&str>) -> Change<String> {
    match changed_form_value(submitted, baseline) {
        Some(value) if value.trim().is_empty() => Change::Clear,
        Some(value) => Change::Set(value),
        None => Change::Missing,
    }
}

fn split_form_list(value: Option<String>) -> Vec<String> {
    value
        .unwrap_or_default()
        .split([',', '\n'])
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .collect()
}

fn parse_optional_price(value: Option<String>) -> AppResult<Option<f64>> {
    let Some(value) = value.map(|value| value.trim().to_string()) else {
        return Ok(None);
    };
    if value.is_empty() {
        return Ok(None);
    }

    value
        .parse::<f64>()
        .map(Some)
        .map_err(|_| AppError::invalid_field("purchase_price", "Purchase price must be a number"))
}

fn join_string_list(values: &[String]) -> String {
    if values.is_empty() {
        "Not set".to_string()
    } else {
        values.join(", ")
    }
}

fn media_view(media: ItemMedia) -> MediaView {
    MediaView {
        url: format!("/{}", media.relative_file_path),
        delete_url: format!("/items/{}/media/{}/delete", media.item_id, media.id),
        media_kind: media.media_kind,
        original_filename: media.original_filename,
        caption: media.caption.unwrap_or_default(),
        mime_type: media.mime_type,
        file_size_label: format!("{} bytes", media.file_size_bytes),
    }
}

fn trip_form_view(trip: &Trip) -> TripFormView {
    TripFormView {
        name: trip.name.clone(),
        destination: trip.destination.clone().unwrap_or_default(),
        start_date: trip.start_date.clone().unwrap_or_default(),
        end_date: trip.end_date.clone().unwrap_or_default(),
        trip_type: trip.trip_type.clone().unwrap_or_default(),
        luggage_type: trip.luggage_type.clone().unwrap_or_default(),
        notes: trip.notes.clone().unwrap_or_default(),
    }
}

fn join_optional_parts<'a>(parts: impl IntoIterator<Item = Option<&'a str>>) -> String {
    let values: Vec<&str> = parts
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .collect();

    if values.is_empty() {
        "No extra details yet".to_string()
    } else {
        values.join(" · ")
    }
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use tower::ServiceExt;

    use crate::app::{self, init_app, open_context};
    use crate::config::{AppConfig, DEFAULT_HOST, DEFAULT_PORT};
    use crate::domain::{NewItem, NewItemMediaInput, NewLocation, NewTrip, NewTripItem};

    use super::*;

    const TEST_JPEG: &[u8] = include_bytes!("../../tests/fixtures/media/swatch.jpg");

    const TEST_HOST: &str = "127.0.0.1:8787";
    const TEST_ORIGIN: &str = "http://127.0.0.1:8787";

    fn local_request(method: Method, path: &str) -> axum::http::request::Builder {
        axum::http::Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, TEST_HOST)
            .extension(ConnectInfo(
                "127.0.0.1:43210".parse::<SocketAddr>().unwrap(),
            ))
    }

    async fn browser_form(
        app: &Router,
        path: &str,
        cookie: Option<&str>,
    ) -> (Option<String>, String) {
        let mut request = local_request(Method::GET, path);
        if let Some(cookie) = cookie {
            request = request.header(header::COOKIE, cookie);
        }
        let response = app
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            response.headers()[header::CONTENT_SECURITY_POLICY]
                .to_str()
                .unwrap()
                .contains("frame-ancestors 'none'")
        );
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        let cookie = response.headers().get(header::SET_COOKIE).map(|cookie| {
            let cookie = cookie.to_str().unwrap();
            assert!(cookie.contains("; HttpOnly"));
            assert!(cookie.contains("; SameSite=Strict"));
            assert!(!cookie.contains("Domain="));
            assert!(!cookie.contains("; Secure"));
            cookie.split_once(';').unwrap().0.to_owned()
        });
        let bytes = to_bytes(response.into_body(), 262_144).await.unwrap();
        let html = std::str::from_utf8(&bytes).unwrap();
        let token = html
            .split_once(r#"name="csrf_token" value=""#)
            .unwrap()
            .1
            .split_once('"')
            .unwrap()
            .0;
        assert_eq!(token.len(), 64);
        (cookie, token.to_owned())
    }

    async fn test_login(
        app: &Router,
        layout: &app::AppLayout,
        previous: Option<&str>,
    ) -> (String, String) {
        let (login_cookie, token) = browser_form(app, "/login", None).await;
        let mut cookies = login_cookie.unwrap();
        if let Some(previous) = previous {
            cookies.push_str("; ");
            cookies.push_str(previous);
        }
        let credential = crate::services::operator_login::issue(&layout.database_file)
            .await
            .unwrap();
        let response = app
            .clone()
            .oneshot(
                local_request(Method::POST, "/login")
                    .header(header::ORIGIN, TEST_ORIGIN)
                    .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .header(header::COOKIE, cookies)
                    .body(Body::from(format!(
                        "credential={credential}&csrf_token={token}"
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(response.headers()[header::LOCATION], "/");
        let mut cookies = response.headers().get_all(header::SET_COOKIE).iter();
        let cookie = cookies.next().unwrap().to_str().unwrap();
        assert!(cookie.contains("; HttpOnly"));
        assert!(cookie.contains("; SameSite=Strict"));
        assert!(!cookie.contains("Domain="));
        assert!(
            cookies
                .next()
                .unwrap()
                .to_str()
                .unwrap()
                .contains("mwh_login=; Path=/login; Max-Age=0")
        );
        let cookie = cookie.split_once(';').unwrap().0.to_owned();
        let (_, csrf) = browser_form(app, "/devices/pairing", Some(&cookie)).await;
        (cookie, csrf)
    }

    #[tokio::test]
    async fn http_log_identifiers_come_from_the_route_and_allowlisted_methods() {
        let app = Router::new().route(
            "/items/{id}",
            axum::routing::any(|request: axum::extract::Request| async move {
                let (method, path) = http_log_labels(&request);
                format!("{method} {path}")
            }),
        );
        let response = app
            .oneshot(
                axum::http::Request::builder()
                    .method("CUSTOM")
                    .uri("/items/fixture-name?notes=fixture-notes")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            to_bytes(response.into_body(), 128).await.unwrap().as_ref(),
            b"OTHER /items/{id}"
        );
        let unmatched = axum::http::Request::builder()
            .uri("/fixture-name")
            .body(Body::empty())
            .unwrap();
        assert_eq!(http_log_labels(&unmatched), ("GET", "unmatched".into()));
    }

    #[tokio::test]
    async fn loopback_browser_requires_configured_host_and_socket_peer() {
        let sandbox = WebSandbox::new();
        let app = loopback_router(sandbox.context().await, api::PairingRateLimit::default());

        let health = app
            .clone()
            .oneshot(
                local_request(Method::GET, "/api/v1/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(health.status(), StatusCode::OK);
        let body = to_bytes(health.into_body(), 1024).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
            serde_json::json!({"status": "ok"})
        );

        for request in [
            local_request(Method::GET, "/api/v1/health").header(header::HOST, "other.test"),
            axum::http::Request::builder()
                .uri("/api/v1/health")
                .header(header::HOST, TEST_HOST),
            axum::http::Request::builder()
                .uri("/api/v1/health")
                .header(header::HOST, TEST_HOST)
                .header("forwarded", "for=127.0.0.1")
                .header("x-forwarded-for", "127.0.0.1")
                .extension(ConnectInfo(
                    "192.0.2.10:43210".parse::<SocketAddr>().unwrap(),
                )),
        ] {
            let response = app
                .clone()
                .oneshot(request.body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
            let request_id = response.headers()["x-request-id"].clone();
            let body = to_bytes(response.into_body(), 2048).await.unwrap();
            let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(value["error"]["code"], "FORBIDDEN");
            assert_eq!(value["error"]["request_id"], request_id.to_str().unwrap());
        }

        for path in [
            "/",
            "/items",
            "/status",
            "/media/items/fixture.jpg",
            "/devices/pairing",
        ] {
            let response = app
                .clone()
                .oneshot(
                    local_request(Method::GET, path)
                        .header(header::ACCEPT, "text/html,application/xhtml+xml")
                        .header(header::COOKIE, "mwh_operator=invalid-fixture")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::SEE_OTHER);
            assert_eq!(response.headers()[header::LOCATION], "/login");
        }
        let unavailable = app
            .clone()
            .oneshot(
                local_request(Method::GET, "/media/items/fixture.jpg")
                    .header(header::ACCEPT, "text/html")
                    .header(header::AUTHORIZATION, "Bearer invalid-fixture")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unavailable.status(), StatusCode::UNAUTHORIZED);
        let body = to_bytes(unavailable.into_body(), 2048).await.unwrap();
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["error"]["code"], "SESSION_REQUIRED");

        let unknown = app
            .oneshot(
                local_request(Method::GET, "/unclassified")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn loopback_operator_login_pairing_rotation_and_logout() {
        let sandbox = WebSandbox::new();
        let context = sandbox.context().await;
        let layout = context.layout.clone();
        let app = loopback_router(context.clone(), api::PairingRateLimit::default());

        let credential = crate::services::operator_login::issue(&layout.database_file)
            .await
            .unwrap();
        let denied_login = app
            .clone()
            .oneshot(
                local_request(Method::POST, "/login")
                    .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(Body::from(format!("credential={credential}")))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(denied_login.status(), StatusCode::FORBIDDEN);
        assert!(
            crate::services::operator_login::consume(&layout.database_file, &credential)
                .await
                .unwrap()
        );

        let (first, old_csrf) = test_login(&app, &layout, None).await;
        let (cookie, csrf) = test_login(&app, &layout, Some(&first)).await;
        let stale = app
            .clone()
            .oneshot(
                local_request(Method::GET, "/devices/pairing")
                    .header(header::COOKIE, first)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(stale.status(), StatusCode::SEE_OTHER);

        for origin in [None, Some("http://127.0.0.1:9999"), Some(TEST_ORIGIN)] {
            let mut request = local_request(Method::POST, "/devices/pairing")
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
            if let Some(origin) = origin {
                request = request.header(header::ORIGIN, origin);
            }
            let supplied_token = if origin == Some(TEST_ORIGIN) {
                &old_csrf
            } else {
                &csrf
            };
            let response = app
                .clone()
                .oneshot(
                    request
                        .body(Body::from(format!("csrf_token={supplied_token}")))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
        }
        assert!(
            context
                .service
                .list_pairing_approvals()
                .await
                .unwrap()
                .is_empty()
        );

        let pair = app
            .clone()
            .oneshot(
                local_request(Method::POST, "/devices/pairing")
                    .header(header::COOKIE, &cookie)
                    .header(header::ORIGIN, TEST_ORIGIN)
                    .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(Body::from(format!(
                        "csrf_token={csrf}&requested_device_name=Fixture"
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(pair.status(), StatusCode::OK);
        assert_eq!(pair.headers()[header::CACHE_CONTROL], "no-store");
        let html = to_bytes(pair.into_body(), 16_384).await.unwrap();
        let html = std::str::from_utf8(&html).unwrap();
        let code = html
            .split_once("<output id=\"pairing-code\"><code>")
            .unwrap()
            .1
            .split_once("</code>")
            .unwrap()
            .0;
        assert_eq!(code.len(), 12);
        assert!(
            code.bytes()
                .all(|byte| b"0123456789ABCDEFGHJKMNPQRSTVWXYZ".contains(&byte))
        );

        let revisit = app
            .clone()
            .oneshot(
                local_request(Method::GET, "/devices/pairing")
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(revisit.status(), StatusCode::OK);
        let html = to_bytes(revisit.into_body(), 16_384).await.unwrap();
        assert!(!std::str::from_utf8(&html).unwrap().contains(code));

        let list = app
            .clone()
            .oneshot(
                local_request(Method::GET, "/api/v1/pairing-approvals")
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list.status(), StatusCode::OK);
        let body = to_bytes(list.into_body(), 16_384).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let approval = &value["approvals"][0];
        assert_eq!(approval["requested_device_name"], "Fixture");
        assert!(approval.get("pairing_code").is_none());

        let logout = app
            .clone()
            .oneshot(
                local_request(Method::POST, "/logout")
                    .header(header::COOKIE, &cookie)
                    .header(header::ORIGIN, TEST_ORIGIN)
                    .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(Body::from(format!("csrf_token={csrf}")))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(logout.status(), StatusCode::SEE_OTHER);
        assert!(
            logout.headers()[header::SET_COOKIE]
                .to_str()
                .unwrap()
                .contains("Max-Age=0")
        );
        let after = app
            .oneshot(
                local_request(Method::GET, "/devices/pairing")
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(after.status(), StatusCode::SEE_OTHER);
    }

    #[tokio::test]
    async fn csrf_login_checks_prelogin_cookie_origin_and_single_use() {
        let sandbox = WebSandbox::new();
        let context = sandbox.context().await;
        let app = loopback_router(context.clone(), api::PairingRateLimit::default());
        let (cookie, csrf) = browser_form(&app, "/login", None).await;
        let (other, _) = browser_form(&app, "/login", None).await;
        let cookie = cookie.unwrap();
        let other = other.unwrap();
        let database = &context.layout.database_file;
        let credential = crate::services::operator_login::issue(database)
            .await
            .unwrap();

        for (request_cookie, origin, proof) in [
            (Some(cookie.as_str()), TEST_ORIGIN, None),
            (Some(other.as_str()), TEST_ORIGIN, Some(csrf.as_str())),
            (
                Some(cookie.as_str()),
                "https://example.invalid",
                Some(csrf.as_str()),
            ),
            (None, TEST_ORIGIN, Some(csrf.as_str())),
        ] {
            let mut request = local_request(Method::POST, "/login")
                .header(header::ORIGIN, origin)
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded");
            let mut form = format!("credential={credential}");
            if let Some(request_cookie) = request_cookie {
                request = request.header(header::COOKIE, request_cookie);
            }
            if let Some(proof) = proof {
                form.push_str(&format!("&csrf_token={proof}"));
            }
            let response = app
                .clone()
                .oneshot(request.body(Body::from(form)).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
            assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        }

        let sign_in = |credential: &str| {
            local_request(Method::POST, "/login")
                .header(header::ORIGIN, TEST_ORIGIN)
                .header(header::COOKIE, &cookie)
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from(format!(
                    "credential={credential}&csrf_token={csrf}"
                )))
                .unwrap()
        };
        let response = app.clone().oneshot(sign_in(&credential)).await.unwrap();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        let fresh = crate::services::operator_login::issue(database)
            .await
            .unwrap();
        let response = app.oneshot(sign_in(&fresh)).await.unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert!(
            crate::services::operator_login::consume(database, &fresh)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn csrf_browser_and_cookie_api_mutations_fail_before_wardrobe_changes() {
        let sandbox = WebSandbox::new();
        let context = sandbox.context().await;
        let item = context
            .service
            .create_item(blank_new_item("Protected fixture"))
            .await
            .unwrap();
        let app = loopback_router(context.clone(), api::PairingRateLimit::default());
        let (cookie, csrf) = test_login(&app, &context.layout, None).await;

        let paths = [
            "/items".to_owned(),
            format!("/items/{}/edit", item.id),
            format!("/items/{}/move", item.id),
            format!("/items/{}/delete", item.id),
            format!("/items/{}/media/example/delete", item.id),
            "/locations".into(),
            "/trips".into(),
            "/trips/example/edit".into(),
            "/trips/example/items".into(),
            "/trips/example/items/entry/edit".into(),
            "/trips/example/items/entry/delete".into(),
            "/devices/pairing".into(),
            "/logout".into(),
        ];
        for path in &paths {
            for (origin, body) in [
                (TEST_ORIGIN, "name=Changed&location_type=Closet".into()),
                (
                    TEST_ORIGIN,
                    "csrf_token=invalid&name=Changed&location_type=Closet".into(),
                ),
                (
                    "https://example.invalid",
                    format!("csrf_token={csrf}&name=Changed&location_type=Closet"),
                ),
            ] {
                let response = app
                    .clone()
                    .oneshot(
                        local_request(Method::POST, path)
                            .header(header::COOKIE, &cookie)
                            .header(header::ORIGIN, origin)
                            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                            .body(Body::from(body))
                            .unwrap(),
                    )
                    .await
                    .unwrap();
                assert_eq!(response.status(), StatusCode::FORBIDDEN, "{path}");
                assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
            }
        }

        for (method, path) in [
            (Method::POST, "/api/v1/items/analyze-photo"),
            (Method::POST, "/api/v1/items/import-suggestion"),
            (Method::POST, "/api/v1/pairing-approvals"),
            (Method::DELETE, "/api/v1/trusted-devices/example"),
        ] {
            for (origin, proof) in [
                (TEST_ORIGIN, None),
                (TEST_ORIGIN, Some("invalid")),
                ("https://example.invalid", Some(csrf.as_str())),
            ] {
                let mut request = local_request(method.clone(), path)
                    .header(header::COOKIE, &cookie)
                    .header(header::ORIGIN, origin)
                    .header(header::CONTENT_TYPE, "application/json");
                if let Some(proof) = proof {
                    request = request.header("x-csrf-token", proof);
                }
                let response = app
                    .clone()
                    .oneshot(request.body(Body::from("{}")).unwrap())
                    .await
                    .unwrap();
                assert_eq!(response.status(), StatusCode::FORBIDDEN, "{path}");
                let request_id = response.headers()["x-request-id"].clone();
                let body = to_bytes(response.into_body(), 2048).await.unwrap();
                let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(body["error"]["code"], "CSRF_INVALID");
                assert_eq!(body["error"]["request_id"], request_id.to_str().unwrap());
            }
        }

        let current = context.service.get_item(&item.id).await.unwrap().unwrap();
        assert_eq!(current.name, "Protected fixture");
        assert_eq!(context.service.list_items().await.unwrap().len(), 1);
        assert!(context.service.list_locations().await.unwrap().is_empty());
        assert!(context.service.list_trips().await.unwrap().is_empty());
        assert!(
            context
                .service
                .list_pairing_approvals()
                .await
                .unwrap()
                .is_empty()
        );
        let new_item = app
            .clone()
            .oneshot(
                local_request(Method::POST, "/items")
                    .header(header::COOKIE, &cookie)
                    .header(header::ORIGIN, TEST_ORIGIN)
                    .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(Body::from(format!("csrf_token={csrf}&name=Valid+fixture")))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(new_item.status(), StatusCode::SEE_OTHER);
        let approval = app
            .oneshot(
                local_request(Method::POST, "/api/v1/pairing-approvals")
                    .header(header::COOKIE, &cookie)
                    .header(header::ORIGIN, TEST_ORIGIN)
                    .header("x-csrf-token", &csrf)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(approval.status(), StatusCode::CREATED);
        assert_eq!(context.service.list_items().await.unwrap().len(), 2);
    }

    #[tokio::test]
    async fn csrf_multipart_checks_first_part_then_preserves_upload_stream() {
        let sandbox = WebSandbox::new();
        let context = sandbox.context().await;
        let item = context
            .service
            .create_item(blank_new_item("Media fixture"))
            .await
            .unwrap();
        let app = loopback_router(context.clone(), api::PairingRateLimit::default());
        let (cookie, csrf) = test_login(&app, &context.layout, None).await;
        let path = format!("/items/{}/media", item.id);
        let part = |proof: &str| {
            format!(
                "--fixture\r\nContent-Disposition: form-data; name=\"csrf_token\"\r\n\r\n{proof}\r\n"
            )
        };
        let mut file = b"--fixture\r\nContent-Disposition: form-data; name=\"file\"; filename=\"fixture.jpg\"\r\nContent-Type: image/jpeg\r\n\r\n".to_vec();
        file.extend_from_slice(TEST_JPEG);
        file.extend_from_slice(b"\r\n");
        let encode_parts = |before: &str, after: &str| {
            let mut chunks = before.as_bytes().to_vec();
            chunks.extend_from_slice(&file);
            chunks.extend_from_slice(after.as_bytes());
            chunks
        };
        let upload = |origin: &str, mut body: Vec<u8>| {
            body.extend_from_slice(b"--fixture--\r\n");
            local_request(Method::POST, &path)
                .header(header::COOKIE, &cookie)
                .header(header::ORIGIN, origin)
                .header(
                    header::CONTENT_TYPE,
                    "multipart/form-data; boundary=fixture",
                )
                .body(Body::from(body))
                .unwrap()
        };

        for (origin, body) in [
            (TEST_ORIGIN, encode_parts("", "")),
            (TEST_ORIGIN, encode_parts(&part("invalid"), "")),
            (TEST_ORIGIN, encode_parts("", &part(&csrf))),
            (TEST_ORIGIN, encode_parts(&part(&csrf), &part(&csrf))),
            ("https://example.invalid", encode_parts(&part(&csrf), "")),
        ] {
            let response = app.clone().oneshot(upload(origin, body)).await.unwrap();
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
            assert!(
                context
                    .service
                    .list_item_media(&item.id)
                    .await
                    .unwrap()
                    .is_empty()
            );
        }

        let response = app
            .oneshot(upload(TEST_ORIGIN, encode_parts(&part(&csrf), "")))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        let files = context.service.list_item_media(&item.id).await.unwrap();
        assert_eq!(files.len(), 1);
        let bytes = MediaStorage::new(context.layout.root)
            .read_relative(&files[0].relative_file_path)
            .await
            .unwrap();
        assert!(bytes.as_slice() == TEST_JPEG);
    }

    #[tokio::test]
    async fn web_patch_item_preserves_unedited_values_and_clears_submitted_empty_fields() {
        let sandbox = WebSandbox::new();
        let context = sandbox.context().await;
        let service = &context.service;
        let location = service
            .create_location(NewLocation {
                name: "Fixture closet".into(),
                location_type: "closet".into(),
                parent_id: None,
                notes: None,
            })
            .await
            .unwrap();
        let item = service
            .create_item(NewItem {
                current_location_id: Some(location.id.clone()),
                usage_contexts: vec!["winter".into(), "skiing".into()],
                condition_issues: vec!["hem, left".into()],
                brand: Some("Original brand".into()),
                notes: Some("Remove this".into()),
                needs_repair: true,
                purchase_price: Some(12.349),
                care_instructions: Some("wash cold\nline dry".into()),
                ..blank_new_item("Fixture coat")
            })
            .await
            .unwrap();
        let mut connection = crate::db::open_connection(&context.layout.database_file)
            .await
            .unwrap();
        sqlx::query("UPDATE items SET acquired_on = '2024-02-31' WHERE id = ?")
            .bind(&item.id)
            .execute(&mut connection)
            .await
            .unwrap();
        let item = service.get_item(&item.id).await.unwrap().unwrap();
        let baseline = serde_json::to_string(&item_form_view(&item)).unwrap();

        let app = loopback_router(context.clone(), api::PairingRateLimit::default());
        let (cookie, csrf) = test_login(&app, &context.layout, None).await;
        let edit_path = format!("/items/{}/edit", item.id);
        let response = app
            .clone()
            .oneshot(
                local_request(Method::GET, &edit_path)
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let page = to_bytes(response.into_body(), 262_144).await.unwrap();
        let page = std::str::from_utf8(&page).unwrap();
        assert!(page.contains(r#"name="edit_baseline""#));
        assert!(page.contains(r#"type="date" name="acquired_on" value="""#));
        assert!(page.contains("&quot;") || page.contains("&#34;"));

        service
            .patch_item(
                &item.id,
                PatchItemRequest {
                    brand: Change::Set("Updated elsewhere".into()),
                    ..PatchItemRequest::default()
                },
            )
            .await
            .unwrap();

        let response = app
            .clone()
            .oneshot(web_patch_form(
                &edit_path,
                &cookie,
                &csrf,
                &[
                    ("edit_baseline", &baseline),
                    ("brand", "Original brand"),
                    ("season", "summer"),
                    ("usage_contexts", "winter, skiing"),
                    ("condition_issues", "hem, left"),
                    ("notes", ""),
                    ("needs_repair_present", "1"),
                    ("purchase_price", "12.35"),
                    ("care_instructions", "wash cold\r\nline dry"),
                    ("acquired_on", ""),
                ],
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        let item = service.get_item(&item.id).await.unwrap().unwrap();
        assert_eq!(item.name, "Fixture coat");
        assert_eq!(
            item.current_location_id.as_deref(),
            Some(location.id.as_str())
        );
        assert_eq!(item.usage_contexts, ["skiing", "summer"]);
        assert_eq!(item.condition_issues, ["hem, left"]);
        assert_eq!(item.brand.as_deref(), Some("Updated elsewhere"));
        assert_eq!(item.purchase_price, Some(12.349));
        assert_eq!(
            item.care_instructions.as_deref(),
            Some("wash cold\nline dry")
        );
        assert_eq!(item.acquired_on.as_deref(), Some("2024-02-31"));
        assert_eq!(item.notes, None);
        assert!(!item.needs_repair);

        let response = app
            .clone()
            .oneshot(web_patch_form(
                &edit_path,
                &cookie,
                &csrf,
                &[("season", "autumn"), ("usage_contexts", "")],
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        let item = service.get_item(&item.id).await.unwrap().unwrap();
        assert!(item.usage_contexts.is_empty());
        assert_eq!(item.season, None);

        let response = app
            .oneshot(web_patch_form(
                &edit_path,
                &cookie,
                &csrf,
                &[("current_location_id", "")],
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            service
                .get_item(&item.id)
                .await
                .unwrap()
                .unwrap()
                .current_location_id,
            Some(location.id)
        );
    }

    #[tokio::test]
    async fn web_patch_trip_and_child_preserve_omission_and_report_wrong_parent() {
        let sandbox = WebSandbox::new();
        let context = sandbox.context().await;
        let service = &context.service;
        let trip = service
            .create_trip(NewTrip {
                name: "Fixture trip".into(),
                destination: Some("Remove".into()),
                start_date: None,
                end_date: None,
                trip_type: None,
                luggage_type: None,
                notes: Some("Keep".into()),
            })
            .await
            .unwrap();
        let unrelated = service
            .create_trip(NewTrip {
                name: "Different trip".into(),
                destination: None,
                start_date: None,
                end_date: None,
                trip_type: None,
                luggage_type: None,
                notes: None,
            })
            .await
            .unwrap();
        let item = service
            .create_item(blank_new_item("Packing fixture"))
            .await
            .unwrap();
        let entry = service
            .add_trip_item(
                &trip.id,
                NewTripItem {
                    item_id: item.id,
                    planned_day: Some("day-1".into()),
                    status: Some("packed".into()),
                    notes: Some("Keep these notes".into()),
                },
            )
            .await
            .unwrap();
        let baseline = serde_json::to_string(&TripItemEditFields {
            planned_day: "day-1".into(),
            status: "packed".into(),
            notes: "Keep these notes".into(),
        })
        .unwrap();
        let app = loopback_router(context.clone(), api::PairingRateLimit::default());
        let (cookie, csrf) = test_login(&app, &context.layout, None).await;

        let path = format!("/trips/{}/edit", trip.id);
        let response = app
            .clone()
            .oneshot(web_patch_form(
                &path,
                &cookie,
                &csrf,
                &[("destination", "")],
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        let trip = service.get_trip(&trip.id).await.unwrap().unwrap();
        assert_eq!(trip.name, "Fixture trip");
        assert_eq!(trip.destination, None);
        assert_eq!(trip.notes.as_deref(), Some("Keep"));

        let wrong_path = format!("/trips/{}/items/{}/edit", unrelated.id, entry.id);
        let response = app
            .clone()
            .oneshot(web_patch_form(
                &wrong_path,
                &cookie,
                &csrf,
                &[("notes", "Wrong parent")],
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);

        service
            .patch_trip_item(
                &trip.id,
                &entry.id,
                PatchTripItemRequest {
                    status: Change::Set("worn".into()),
                    ..PatchTripItemRequest::default()
                },
            )
            .await
            .unwrap();
        let path = format!("/trips/{}/items/{}/edit", trip.id, entry.id);
        let response = app
            .oneshot(web_patch_form(
                &path,
                &cookie,
                &csrf,
                &[
                    ("edit_baseline", &baseline),
                    ("planned_day", ""),
                    ("status", "packed"),
                ],
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        let entries = service.list_trip_items(&trip.id).await.unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].planned_day, None);
        assert_eq!(entries[0].status.as_deref(), Some("worn"));
        assert_eq!(entries[0].notes.as_deref(), Some("Keep these notes"));
    }

    #[tokio::test]
    async fn web_optional_reference_selects_allow_top_level_unassigned_and_clear() {
        let sandbox = WebSandbox::new();
        let context = sandbox.context().await;
        let service = &context.service;
        let app = loopback_router(context.clone(), api::PairingRateLimit::default());
        let (cookie, csrf) = test_login(&app, &context.layout, None).await;

        let create_root = app
            .clone()
            .oneshot(web_patch_form(
                "/locations",
                &cookie,
                &csrf,
                &[
                    ("name", "Fixture closet"),
                    ("location_type", "closet"),
                    ("parent_id", ""),
                ],
            ))
            .await
            .unwrap();
        assert_eq!(create_root.status(), StatusCode::SEE_OTHER);
        let locations = service.list_locations().await.unwrap();
        assert_eq!(locations.len(), 1);
        assert!(locations[0].parent_id.is_none());
        let location_id = &locations[0].id;

        for (name, selected, expected) in [
            ("Fixture scarf", "", None),
            (
                "Fixture coat",
                location_id.as_str(),
                Some(location_id.as_str()),
            ),
        ] {
            let response = app
                .clone()
                .oneshot(web_patch_form(
                    "/items",
                    &cookie,
                    &csrf,
                    &[("name", name), ("current_location_id", selected)],
                ))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::SEE_OTHER);
            let id = response.headers()[header::LOCATION]
                .to_str()
                .unwrap()
                .strip_prefix("/items/")
                .unwrap();
            let item = service.get_item(id).await.unwrap().unwrap();
            assert_eq!(item.current_location_id.as_deref(), expected);
            if selected.is_empty() {
                continue;
            }

            let move_path = format!("/items/{id}/move");
            let invalid = app
                .clone()
                .oneshot(web_patch_form(
                    &move_path,
                    &cookie,
                    &csrf,
                    &[("to_location_id", " ")],
                ))
                .await
                .unwrap();
            assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);
            assert_eq!(
                service
                    .get_item(id)
                    .await
                    .unwrap()
                    .unwrap()
                    .current_location_id
                    .as_deref(),
                Some(location_id.as_str())
            );

            let clear = app
                .clone()
                .oneshot(web_patch_form(
                    &move_path,
                    &cookie,
                    &csrf,
                    &[("to_location_id", "")],
                ))
                .await
                .unwrap();
            assert_eq!(clear.status(), StatusCode::SEE_OTHER);
            assert!(
                service
                    .get_item(id)
                    .await
                    .unwrap()
                    .unwrap()
                    .current_location_id
                    .is_none()
            );
            let movement = service.get_item_movements(id).await.unwrap();
            assert_eq!(movement.len(), 1);
            assert_eq!(
                movement[0].from_location_id.as_deref(),
                Some(location_id.as_str())
            );
            assert!(movement[0].to_location_id.is_none());
        }
    }

    #[tokio::test]
    async fn web_calendar_date_forms_reject_invalid_dates_and_round_trip_valid_values() {
        let sandbox = WebSandbox::new();
        let context = sandbox.context().await;
        let service = &context.service;
        let app = loopback_router(context.clone(), api::PairingRateLimit::default());
        let (cookie, csrf) = test_login(&app, &context.layout, None).await;
        let submit = |path: &str, fields: &[(&str, &str)]| {
            app.clone()
                .oneshot(web_patch_form(path, &cookie, &csrf, fields))
        };

        for (resource, field, invalid) in [
            ("/items", "acquired_on", "2025-02-29"),
            ("/items", "production_date", "2024-04-31"),
            ("/items", "recorded_use_dates", "2024-02-29, 2024-13-01"),
            ("/trips", "start_date", "1900-02-29"),
            ("/trips", "end_date", "2024-11-31"),
        ] {
            let response = submit(
                resource,
                &[("name", "Synthetic invalid date"), (field, invalid)],
            )
            .await
            .unwrap();
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{field}");
        }
        let dates_backwards = submit(
            "/trips",
            &[
                ("name", "Reversed fixture trip"),
                ("start_date", "2024-03-01"),
                ("end_date", "2024-02-29"),
            ],
        )
        .await
        .unwrap();
        assert_eq!(dates_backwards.status(), StatusCode::BAD_REQUEST);
        assert!(service.list_items().await.unwrap().is_empty());
        assert!(service.list_trips().await.unwrap().is_empty());

        let item = submit(
            "/items",
            &[
                ("name", "Synthetic item"),
                ("acquired_on", "2024-02-29"),
                ("production_date", "2024"),
            ],
        )
        .await
        .unwrap();
        assert_eq!(item.status(), StatusCode::SEE_OTHER);
        let item_id = item.headers()[header::LOCATION]
            .to_str()
            .unwrap()
            .strip_prefix("/items/")
            .unwrap();
        let item_edit_path = format!("/items/{item_id}/edit");
        let invalid_item_edit = submit(
            &item_edit_path,
            &[
                ("acquired_on", "2024-02-30"),
                ("notes", "Must stay untouched"),
            ],
        )
        .await
        .unwrap();
        assert_eq!(invalid_item_edit.status(), StatusCode::BAD_REQUEST);
        let item = service.get_item(item_id).await.unwrap().unwrap();
        assert_eq!(item.acquired_on.as_deref(), Some("2024-02-29"));
        assert_eq!(item.production_date.as_deref(), Some("2024"));
        assert_eq!(item.notes, None);
        let clear_item_date = submit(&item_edit_path, &[("acquired_on", "")])
            .await
            .unwrap();
        assert_eq!(clear_item_date.status(), StatusCode::SEE_OTHER);
        assert!(
            service
                .get_item(item_id)
                .await
                .unwrap()
                .unwrap()
                .acquired_on
                .is_none()
        );

        let trip = submit(
            "/trips",
            &[
                ("name", "Synthetic trip"),
                ("start_date", "2024-02-29"),
                ("end_date", "2024-03-01"),
            ],
        )
        .await
        .unwrap();
        assert_eq!(trip.status(), StatusCode::SEE_OTHER);
        let trip_id = trip.headers()[header::LOCATION]
            .to_str()
            .unwrap()
            .strip_prefix("/trips/")
            .unwrap();
        let trip_edit_path = format!("/trips/{trip_id}/edit");
        let invalid_order = submit(
            &trip_edit_path,
            &[
                ("start_date", "2024-03-02"),
                ("notes", "Must stay untouched"),
            ],
        )
        .await
        .unwrap();
        assert_eq!(invalid_order.status(), StatusCode::BAD_REQUEST);
        let trip = service.get_trip(trip_id).await.unwrap().unwrap();
        assert_eq!(trip.start_date.as_deref(), Some("2024-02-29"));
        assert_eq!(trip.end_date.as_deref(), Some("2024-03-01"));
        assert_eq!(trip.notes, None);
        let clear_trip_date = submit(&trip_edit_path, &[("end_date", "")]).await.unwrap();
        assert_eq!(clear_trip_date.status(), StatusCode::SEE_OTHER);
        let trip = service.get_trip(trip_id).await.unwrap().unwrap();
        assert_eq!(trip.start_date.as_deref(), Some("2024-02-29"));
        assert!(trip.end_date.is_none());
    }

    #[tokio::test]
    async fn web_trip_edit_preserves_unedited_historical_calendar_values() {
        let sandbox = WebSandbox::new();
        let context = sandbox.context().await;
        let service = &context.service;
        let trip = service
            .create_trip(NewTrip {
                name: "Synthetic historical trip".into(),
                destination: None,
                start_date: None,
                end_date: None,
                trip_type: None,
                luggage_type: None,
                notes: None,
            })
            .await
            .unwrap();
        let mut connection = crate::db::open_connection(&context.layout.database_file)
            .await
            .unwrap();
        sqlx::query(
            "UPDATE trips SET start_date = '2025-02-29', end_date = '2024-12-01' WHERE id = ?",
        )
        .bind(&trip.id)
        .execute(&mut connection)
        .await
        .unwrap();
        let before = service.get_trip(&trip.id).await.unwrap().unwrap();
        let baseline = serde_json::to_string(&trip_form_view(&before)).unwrap();

        let app = loopback_router(context.clone(), api::PairingRateLimit::default());
        let (cookie, csrf) = test_login(&app, &context.layout, None).await;
        let response = app
            .clone()
            .oneshot(
                local_request(Method::GET, &format!("/trips/{}", trip.id))
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let html = to_bytes(response.into_body(), 262_144).await.unwrap();
        let html = std::str::from_utf8(&html).unwrap();
        assert!(html.contains(r#"name="start_date" value="2025-02-29""#));
        assert!(html.contains(r#"name="edit_baseline""#));

        let response = app
            .oneshot(web_patch_form(
                &format!("/trips/{}/edit", trip.id),
                &cookie,
                &csrf,
                &[
                    ("edit_baseline", &baseline),
                    ("start_date", "2025-02-29"),
                    ("end_date", "2024-12-01"),
                    ("notes", "Edited notes"),
                ],
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        let after = service.get_trip(&trip.id).await.unwrap().unwrap();
        assert_eq!(after.start_date, before.start_date);
        assert_eq!(after.end_date, before.end_date);
        assert_eq!(after.notes.as_deref(), Some("Edited notes"));
    }

    fn web_patch_form(
        path: &str,
        cookie: &str,
        csrf: &str,
        fields: &[(&str, &str)],
    ) -> Request<Body> {
        use std::fmt::Write as _;
        let mut form = format!("csrf_token={csrf}");
        for (key, value) in fields {
            write!(form, "&{key}=").unwrap();
            for byte in value.bytes() {
                write!(form, "%{byte:02X}").unwrap();
            }
        }
        local_request(Method::POST, path)
            .header(header::COOKIE, cookie)
            .header(header::ORIGIN, TEST_ORIGIN)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from(form))
            .unwrap()
    }

    fn blank_new_item(name: &str) -> NewItem {
        NewItem {
            name: name.to_string(),
            category: None,
            subcategory: None,
            brand: None,
            size: None,
            color_primary: None,
            color_secondary: None,
            material: None,
            season: None,
            usage_contexts: Vec::new(),
            formality: None,
            status: None,
            lifecycle_state: None,
            current_location_id: None,
            remembered_last_used: None,
            recorded_use_dates: Vec::new(),
            production_date: None,
            acquired_on: None,
            purchase_price: None,
            acquisition_source: None,
            provenance_type: None,
            care_instructions: None,
            last_cleaned_on: None,
            last_repaired_on: None,
            needs_repair: false,
            condition_level: None,
            condition_issues: Vec::new(),
            fit_notes: None,
            alteration_notes: None,
            notes: None,
        }
    }

    #[tokio::test]
    async fn home_page_renders_dashboard() {
        let sandbox = WebSandbox::new();
        let context = sandbox.context().await;

        context
            .service
            .create_item(NewItem {
                name: "Field Jacket".to_string(),
                category: Some("Outerwear".to_string()),
                subcategory: None,
                brand: Some("Archive".to_string()),
                size: Some("L".to_string()),
                color_primary: None,
                color_secondary: None,
                material: None,
                season: None,
                formality: None,
                status: Some("ready".to_string()),
                current_location_id: None,
                notes: None,
                ..blank_new_item("")
            })
            .await
            .expect("create sample item");

        let app = router(context);
        let response = app
            .oneshot(Request::builder().uri("/").body(Body::empty()).unwrap())
            .await
            .expect("home route response");

        assert_eq!(response.status(), StatusCode::OK);

        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("read body");
        let html = String::from_utf8(body.to_vec()).expect("valid utf-8 html");

        assert!(html.contains("Wardrobe Dashboard"));
        assert!(html.contains("Field Jacket"));
        assert!(html.contains("Recent Items"));
    }

    #[tokio::test]
    async fn items_page_applies_filter_query() {
        let sandbox = WebSandbox::new();
        let context = sandbox.context().await;
        let _ = context
            .service
            .create_item(NewItem {
                name: "Summer Blazer".to_string(),
                category: Some("Outerwear".to_string()),
                subcategory: None,
                brand: Some("Example".to_string()),
                size: None,
                color_primary: None,
                color_secondary: None,
                material: None,
                season: Some("Summer".to_string()),
                formality: None,
                status: Some("ready".to_string()),
                current_location_id: None,
                notes: Some("Rome trip".to_string()),
                ..blank_new_item("")
            })
            .await
            .expect("create item");
        let _ = context
            .service
            .create_item(NewItem {
                name: "Winter Coat".to_string(),
                category: Some("Outerwear".to_string()),
                subcategory: None,
                brand: Some("Archive".to_string()),
                size: None,
                color_primary: None,
                color_secondary: None,
                material: None,
                season: Some("Winter".to_string()),
                formality: None,
                status: Some("storage".to_string()),
                current_location_id: None,
                notes: None,
                ..blank_new_item("")
            })
            .await
            .expect("create item");

        let app = router(context);
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/items?brand=Example&season=Summer&status=ready")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("items route response");

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("read body");
        let html = String::from_utf8(body.to_vec()).expect("valid utf-8 html");

        assert!(html.contains("Summer Blazer"));
        assert!(!html.contains("Winter Coat"));
    }

    #[tokio::test]
    async fn item_form_page_includes_item_suggestion_assets() {
        let sandbox = WebSandbox::new();
        let app = router(sandbox.context().await);

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/items/new")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("item form response");

        assert_eq!(response.status(), StatusCode::OK);

        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("read body");
        let html = String::from_utf8(body.to_vec()).expect("valid utf-8 html");

        assert!(html.contains("item-photo-analysis-form"));
        assert!(html.contains("/api/v1/items/analyze-photo"));
        assert!(html.contains("item-suggestion-import-form"));
        assert!(html.contains("/api/v1/items/import-suggestion"));
        assert!(html.contains("MWH_ITEM_SUGGESTION_V1"));
        assert!(html.contains("/assets/item-analysis.js"));
    }

    #[tokio::test]
    async fn item_detail_page_renders_media_gallery() {
        let sandbox = WebSandbox::new();
        let context = sandbox.context().await;
        let item = context
            .service
            .create_item(NewItem {
                name: "Travel Sweater".to_string(),
                category: None,
                subcategory: None,
                brand: None,
                size: None,
                color_primary: None,
                color_secondary: None,
                material: None,
                season: None,
                formality: None,
                status: None,
                current_location_id: None,
                notes: None,
                ..blank_new_item("")
            })
            .await
            .expect("create sample item");
        context
            .service
            .attach_item_media(
                &item.id,
                NewItemMediaInput {
                    media_kind: String::new(),
                    original_filename: Some("coat.jpg".to_string()),
                    mime_type: "image/jpeg".to_string(),
                    caption: Some("Front view".to_string()),
                    bytes: TEST_JPEG.to_vec(),
                },
            )
            .await
            .expect("attach sample media");

        let app = router(context);
        let response = app
            .oneshot(
                Request::builder()
                    .uri(format!("/items/{}", item.id))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("item detail response");

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("read body");
        let html = String::from_utf8(body.to_vec()).expect("valid utf-8 html");

        assert!(html.contains("Travel Sweater"));
        assert!(html.contains("Front view"));
        assert!(html.contains("Media Gallery"));
    }

    #[tokio::test]
    async fn item_delete_and_media_delete_routes_redirect_and_remove_files() {
        let sandbox = WebSandbox::new();
        let context = sandbox.context().await;
        let item = context
            .service
            .create_item(NewItem {
                name: "Delete Web Shell".to_string(),
                ..blank_new_item("")
            })
            .await
            .expect("create sample item");
        let media = context
            .service
            .attach_item_media(
                &item.id,
                NewItemMediaInput {
                    media_kind: String::new(),
                    original_filename: Some("delete-web-shell.jpg".to_string()),
                    mime_type: "image/jpeg".to_string(),
                    caption: Some("Front".to_string()),
                    bytes: TEST_JPEG.to_vec(),
                },
            )
            .await
            .expect("attach sample media");
        let media_path = sandbox.data_dir.join(&media.relative_file_path);
        assert!(media_path.exists());

        let app = router(context);
        let delete_media = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/items/{}/media/{}/delete", item.id, media.id))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("delete media response");
        assert_eq!(delete_media.status(), StatusCode::SEE_OTHER);
        assert!(!media_path.exists());

        let delete_item = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/items/{}/delete", item.id))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("delete item response");
        assert_eq!(delete_item.status(), StatusCode::SEE_OTHER);
    }

    #[tokio::test]
    async fn locations_page_renders_nested_paths() {
        let sandbox = WebSandbox::new();
        let context = sandbox.context().await;
        let root = context
            .service
            .create_location(NewLocation {
                name: "Treviso House".to_string(),
                location_type: "House".to_string(),
                parent_id: None,
                notes: None,
            })
            .await
            .expect("create root location");
        context
            .service
            .create_location(NewLocation {
                name: "Bedroom Closet".to_string(),
                location_type: "Closet".to_string(),
                parent_id: Some(root.id),
                notes: None,
            })
            .await
            .expect("create nested location");

        let app = router(context);
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/locations")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("locations route response");

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("read body");
        let html = String::from_utf8(body.to_vec()).expect("valid utf-8 html");

        assert!(html.contains("Treviso House"));
        assert!(html.contains("Bedroom Closet"));
        assert!(html.contains("Top-level"));
    }

    #[tokio::test]
    async fn item_detail_page_renders_movement_history() {
        let sandbox = WebSandbox::new();
        let context = sandbox.context().await;
        let location = context
            .service
            .create_location(NewLocation {
                name: "Suitcase".to_string(),
                location_type: "Luggage".to_string(),
                parent_id: None,
                notes: None,
            })
            .await
            .expect("create location");
        let item = context
            .service
            .create_item(NewItem {
                name: "Travel Tee".to_string(),
                category: None,
                subcategory: None,
                brand: None,
                size: None,
                color_primary: None,
                color_secondary: None,
                material: None,
                season: None,
                formality: None,
                status: None,
                current_location_id: None,
                notes: None,
                ..blank_new_item("")
            })
            .await
            .expect("create item");
        context
            .service
            .move_item(
                &item.id,
                crate::domain::MoveItemInput {
                    to_location_id: Some(location.id),
                    reason: Some("packing".to_string()),
                    notes: None,
                },
            )
            .await
            .expect("move item");

        let app = router(context);
        let response = app
            .oneshot(
                Request::builder()
                    .uri(format!("/items/{}", item.id))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("item detail response");

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("read body");
        let html = String::from_utf8(body.to_vec()).expect("valid utf-8 html");

        assert!(html.contains("Movement History"));
        assert!(html.contains("packing"));
        assert!(html.contains("Suitcase"));
    }

    #[tokio::test]
    async fn trips_page_renders_created_trip() {
        let sandbox = WebSandbox::new();
        let context = sandbox.context().await;
        context
            .service
            .create_trip(NewTrip {
                name: "Berlin Weekend".to_string(),
                destination: Some("Berlin".to_string()),
                start_date: Some("2026-06-01".to_string()),
                end_date: Some("2026-06-03".to_string()),
                trip_type: Some("leisure".to_string()),
                luggage_type: Some("carry-on".to_string()),
                notes: None,
            })
            .await
            .expect("create trip");

        let app = router(context);
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/trips")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("trips route response");

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("read body");
        let html = String::from_utf8(body.to_vec()).expect("valid utf-8 html");

        assert!(html.contains("Berlin Weekend"));
        assert!(html.contains("carry-on") || html.contains("Berlin"));
    }

    #[tokio::test]
    async fn trip_detail_page_renders_packing_list() {
        let sandbox = WebSandbox::new();
        let context = sandbox.context().await;
        let item = context
            .service
            .create_item(NewItem {
                name: "Merino Tee".to_string(),
                category: None,
                subcategory: None,
                brand: None,
                size: None,
                color_primary: None,
                color_secondary: None,
                material: None,
                season: None,
                formality: None,
                status: None,
                current_location_id: None,
                notes: None,
                ..blank_new_item("")
            })
            .await
            .expect("create item");
        let trip = context
            .service
            .create_trip(NewTrip {
                name: "Rome Weekend".to_string(),
                destination: None,
                start_date: None,
                end_date: None,
                trip_type: None,
                luggage_type: None,
                notes: None,
            })
            .await
            .expect("create trip");
        context
            .service
            .add_trip_item(
                &trip.id,
                NewTripItem {
                    item_id: item.id,
                    planned_day: Some("day-1".to_string()),
                    status: Some("planned".to_string()),
                    notes: Some("Pack in outer pocket".to_string()),
                },
            )
            .await
            .expect("add trip item");

        let app = router(context);
        let response = app
            .oneshot(
                Request::builder()
                    .uri(format!("/trips/{}", trip.id))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("trip detail response");

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("read body");
        let html = String::from_utf8(body.to_vec()).expect("valid utf-8 html");

        assert!(html.contains("Packing List"));
        assert!(html.contains("Merino Tee"));
        assert!(html.contains("Pack in outer pocket"));
    }

    #[tokio::test]
    async fn media_route_serves_uploaded_bytes() {
        let sandbox = WebSandbox::new();
        let context = sandbox.context().await;
        let item = context
            .service
            .create_item(NewItem {
                name: "Trail Vest".to_string(),
                category: None,
                subcategory: None,
                brand: None,
                size: None,
                color_primary: None,
                color_secondary: None,
                material: None,
                season: None,
                formality: None,
                status: None,
                current_location_id: None,
                notes: None,
                ..blank_new_item("")
            })
            .await
            .expect("create sample item");
        let media = context
            .service
            .attach_item_media(
                &item.id,
                NewItemMediaInput {
                    media_kind: String::new(),
                    original_filename: Some("vest.jpg".to_string()),
                    mime_type: "image/jpeg".to_string(),
                    caption: None,
                    bytes: TEST_JPEG.to_vec(),
                },
            )
            .await
            .expect("attach sample media");

        let app = router(context);
        let response = app
            .oneshot(
                Request::builder()
                    .uri(format!("/{}", media.relative_file_path))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("media route response");

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("read body");
        assert_eq!(&body[..], TEST_JPEG);
    }

    #[tokio::test]
    async fn browser_fallback_and_extraction_errors_are_html_and_private() {
        let sandbox = WebSandbox::new();
        let context = sandbox.context().await;
        let app = loopback_router(context.clone(), api::PairingRateLimit::default());
        let (cookie, csrf) = test_login(&app, &context.layout, None).await;

        for (request, status, code) in [
            (
                local_request(Method::GET, "/missing-private-fixture")
                    .body(Body::empty())
                    .unwrap(),
                StatusCode::NOT_FOUND,
                "NOT_FOUND",
            ),
            (
                local_request(Method::GET, "/logout")
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
                StatusCode::METHOD_NOT_ALLOWED,
                "METHOD_NOT_ALLOWED",
            ),
            (
                local_request(Method::GET, "/items?q=first&q=private-fixture")
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
                StatusCode::BAD_REQUEST,
                "INVALID_REQUEST",
            ),
            (
                web_patch_form(
                    "/items",
                    &cookie,
                    &csrf,
                    &[("name", "first"), ("name", "private-fixture")],
                ),
                StatusCode::BAD_REQUEST,
                "INVALID_REQUEST",
            ),
        ] {
            let response = app.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), status);
            assert_eq!(
                response.headers()[header::CONTENT_TYPE],
                "text/html; charset=utf-8"
            );
            assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
            assert!(
                response
                    .headers()
                    .contains_key(header::CONTENT_SECURITY_POLICY)
            );
            if status == StatusCode::METHOD_NOT_ALLOWED {
                assert!(
                    response.headers()[header::ALLOW]
                        .to_str()
                        .unwrap()
                        .contains("POST")
                );
            }
            let request_id = response.headers()["x-request-id"]
                .to_str()
                .unwrap()
                .to_owned();
            let body = to_bytes(response.into_body(), 262_144).await.unwrap();
            let html = std::str::from_utf8(&body).unwrap();
            assert!(html.contains(&format!("<code>{request_id}</code>")));
            assert!(html.contains(&format!("<code>{code}</code>")));
            assert!(!html.contains("private-fixture"));
        }
        assert!(context.service.list_items().await.unwrap().is_empty());

        let response = app
            .oneshot(
                local_request(Method::GET, "/assets/unknown.css")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert!(!response.headers().contains_key(header::CONTENT_TYPE));
    }

    #[tokio::test]
    async fn failed_login_retains_a_correlated_retry_form_without_echoing_credential() {
        let sandbox = WebSandbox::new();
        let app = loopback_router(sandbox.context().await, api::PairingRateLimit::default());
        let (prelogin, csrf) = browser_form(&app, "/login", None).await;
        let prelogin = prelogin.unwrap();
        let response = app
            .oneshot(web_patch_form(
                "/login",
                &prelogin,
                &csrf,
                &[("credential", "synthetic-private-input")],
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        assert!(
            response.headers()[header::SET_COOKIE]
                .to_str()
                .unwrap()
                .starts_with("mwh_login=")
        );
        assert!(
            !response.headers()[header::SET_COOKIE]
                .to_str()
                .unwrap()
                .starts_with(&prelogin)
        );
        let request_id = response.headers()["x-request-id"]
            .to_str()
            .unwrap()
            .to_owned();
        let body = to_bytes(response.into_body(), 262_144).await.unwrap();
        let html = std::str::from_utf8(&body).unwrap();
        assert!(html.contains(&format!("<code>{request_id}</code>")));
        assert!(html.contains("invalid or expired"));
        assert!(html.contains(r#"name="csrf_token" value=""#));
        assert!(!html.contains("synthetic-private-input"));
        assert!(!html.contains(&csrf));
    }

    #[tokio::test]
    async fn status_page_renders_safe_live_health() {
        let sandbox = WebSandbox::new();
        let context = sandbox.context().await;

        context
            .service
            .create_location(NewLocation {
                name: "Entry Closet".to_string(),
                location_type: "Closet".to_string(),
                parent_id: None,
                notes: None,
            })
            .await
            .expect("create sample location");
        context
            .service
            .create_trip(NewTrip {
                name: "Milan Work Trip".to_string(),
                destination: Some("Milan".to_string()),
                start_date: None,
                end_date: None,
                trip_type: Some("work".to_string()),
                luggage_type: None,
                notes: None,
            })
            .await
            .expect("create sample trip");

        let app = router(context);
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/status")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("status route response");

        assert_eq!(response.status(), StatusCode::OK);

        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("read body");
        let html = String::from_utf8(body.to_vec()).expect("valid utf-8 html");

        assert!(html.contains("System Status"));
        assert!(html.contains("The wardrobe database is available."));
        assert!(html.contains("mywardrobehelper doctor"));
        assert_eq!(html.matches(r#"<p class="stat-value">1</p>"#).count(), 2);
        assert!(!html.contains(sandbox.data_dir.to_str().unwrap()));
        assert!(!html.contains("Recent Issues"));
    }

    struct WebSandbox {
        root: PathBuf,
        data_dir: PathBuf,
    }

    impl WebSandbox {
        fn new() -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);

            let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
            let root = env::temp_dir().join(format!(
                "mywardrobehelper-web-test-{}-{}",
                std::process::id(),
                unique
            ));

            Self {
                data_dir: root.join("data"),
                root,
            }
        }

        async fn context(&self) -> AppContext {
            let config = AppConfig {
                host: DEFAULT_HOST.to_string(),
                port: DEFAULT_PORT,
                data_dir: self.data_dir.clone(),
                log_level: crate::infra::LogLevel::Info,
            };

            init_app(&config).await.expect("initialize database");
            open_context(config).await.expect("open app context")
        }
    }

    impl Drop for WebSandbox {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
}
