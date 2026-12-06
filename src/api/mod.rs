pub(crate) mod media_transport;
mod pairing_limit;

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use axum::extract::{
    ConnectInfo, DefaultBodyLimit, Extension, FromRequest, Path, Query, Request, State,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::app::AppContext;
use crate::domain::patch::{
    PatchItemRequest, PatchPhysicalTagRequest, PatchTripItemRequest, PatchTripRequest,
};
use crate::domain::{
    CompletePairingInput, DeviceSession, DeviceSessionLease, Item, ItemFilter, ItemMedia,
    ItemPhotoAnalysisSuggestion, Location, MoveItemInput, Movement, NewItem, NewLocation,
    NewPairingApproval, NewPhysicalTag, NewTrip, NewTripItem, OpenDeviceSessionRequest,
    PairingApproval, PhysicalTag, RefreshDeviceSessionRequest, ResolvePhysicalTagInput,
    ResolvedPhysicalTag, SessionChallengeRequest, SessionChallengeResponse, Trip, TripItem,
    TrustedDevice, TrustedDeviceBundle,
};
use crate::error::{
    AnalysisError, AppError, AppResult, ITEM_MISSING, LOCATION_MISSING, SecurityError, TAG_MISSING,
    TRIP_MISSING,
};
use crate::infra::ResponseLogContext;
use crate::infra::media_storage::MediaStorage;
use crate::services::WardrobeService;

pub use pairing_limit::PairingRateLimit;

/// Assigned by the local web listener after validating the peer, host and operator cookie.
#[derive(Clone, Copy)]
pub(crate) struct OperatorPrincipal;

/// Assigned by device authentication after validating an active lease.
#[derive(Clone)]
struct DevicePrincipal {
    session_id: String,
}

#[derive(Clone)]
struct ApiState {
    context: AppContext,
    pairing: PairingRateLimit,
    transport_kind: &'static str,
}

#[derive(Debug, Serialize)]
struct HealthResponse {
    status: &'static str,
}

#[derive(Debug, Serialize)]
struct ServerInfoResponse {
    application: &'static str,
    version: &'static str,
    item_count: i64,
    location_count: i64,
    trip_count: i64,
}

#[derive(Debug, Serialize)]
struct ItemsListResponse {
    items: Vec<ItemResponse>,
}

#[derive(Debug, Serialize)]
struct LocationsListResponse {
    locations: Vec<LocationResponse>,
}

#[derive(Debug, Serialize)]
struct TripsListResponse {
    trips: Vec<TripResponse>,
}

#[derive(Debug, Serialize)]
struct PhysicalTagsListResponse {
    tags: Vec<PhysicalTagResponse>,
}

#[derive(Debug, Serialize)]
struct PairingApprovalsListResponse {
    approvals: Vec<PairingApprovalResponse>,
}

#[derive(Debug, Serialize)]
struct TrustedDevicesListResponse {
    devices: Vec<TrustedDeviceResponse>,
}

#[derive(Debug, Serialize)]
struct DeviceSessionsListResponse {
    sessions: Vec<DeviceSessionResponse>,
}

#[derive(Debug, Serialize)]
struct ItemPhotoAnalysisResponse {
    suggestion: ItemPhotoAnalysisSuggestion,
}

#[derive(Debug, Serialize)]
struct ItemSuggestionBootstrapResponse {
    format: &'static str,
    prompt: &'static str,
}

#[derive(Debug, Serialize)]
struct TripItemsListResponse {
    trip_items: Vec<TripItemResponse>,
}

#[derive(Debug, Serialize)]
struct ResolvedPhysicalTagResponse {
    tag: PhysicalTagResponse,
    entity_name: Option<String>,
}

#[derive(Debug, Serialize)]
struct PairingApprovalResponse {
    id: String,
    requested_device_name: Option<String>,
    status: String,
    expires_at: String,
    consumed_at: Option<String>,
    created_at: String,
}

#[derive(Debug, Serialize)]
struct IssuedPairingApprovalResponse {
    #[serde(flatten)]
    approval: PairingApprovalResponse,
    pairing_code: String,
}

#[derive(Debug, Serialize)]
struct TrustedDeviceResponse {
    id: String,
    display_name: String,
    certificate_pem: String,
    certificate_fingerprint_sha256: String,
    status: String,
    paired_at: String,
    last_seen_at: Option<String>,
    revoked_at: Option<String>,
    notes: Option<String>,
}

#[derive(Debug, Serialize)]
struct TrustedDeviceBundleResponse {
    device: TrustedDeviceResponse,
    certificate_pem: String,
    private_key_pem: String,
    ca_certificate_pem: String,
}

#[derive(Debug, Serialize)]
struct DeviceSessionResponse {
    id: String,
    device_id: String,
    status: String,
    transport_kind: String,
    transport_address: Option<String>,
    started_at: String,
    last_heartbeat_at: String,
    expires_at: String,
    ended_at: Option<String>,
    end_reason: Option<String>,
}

#[derive(Debug, Serialize)]
struct MovementsListResponse {
    movements: Vec<MovementResponse>,
}

#[derive(Debug, Serialize)]
struct ItemResponse {
    id: String,
    name: String,
    category: Option<String>,
    subcategory: Option<String>,
    brand: Option<String>,
    size: Option<String>,
    color_primary: Option<String>,
    color_secondary: Option<String>,
    material: Option<String>,
    season: Option<String>,
    usage_contexts: Vec<String>,
    formality: Option<String>,
    status: Option<String>,
    lifecycle_state: Option<String>,
    current_location_id: Option<String>,
    remembered_last_used: Option<String>,
    recorded_use_dates: Vec<String>,
    last_used_on: Option<String>,
    wear_count: i64,
    production_date: Option<String>,
    acquired_on: Option<String>,
    purchase_price: Option<f64>,
    cost_per_wear: Option<f64>,
    acquisition_source: Option<String>,
    provenance_type: Option<String>,
    care_instructions: Option<String>,
    last_cleaned_on: Option<String>,
    last_repaired_on: Option<String>,
    needs_repair: bool,
    condition_level: Option<String>,
    condition_issues: Vec<String>,
    fit_notes: Option<String>,
    alteration_notes: Option<String>,
    notes: Option<String>,
    created_at: String,
    updated_at: String,
}

#[derive(Debug, Serialize)]
struct ItemMediaResponse {
    id: String,
    item_id: String,
    media_kind: String,
    relative_file_path: String,
    original_filename: String,
    mime_type: String,
    file_size_bytes: i64,
    duration_ms: Option<i64>,
    width: Option<i64>,
    height: Option<i64>,
    caption: Option<String>,
    sort_order: i64,
    created_at: String,
}

#[derive(Debug, Serialize)]
struct MovementResponse {
    id: String,
    item_id: String,
    from_location_id: Option<String>,
    to_location_id: Option<String>,
    reason: Option<String>,
    notes: Option<String>,
    moved_at: String,
}

#[derive(Debug, Serialize)]
struct TripResponse {
    id: String,
    name: String,
    destination: Option<String>,
    start_date: Option<String>,
    end_date: Option<String>,
    trip_type: Option<String>,
    luggage_type: Option<String>,
    notes: Option<String>,
    created_at: String,
    updated_at: String,
}

#[derive(Debug, Serialize)]
struct TripItemResponse {
    id: String,
    trip_id: String,
    item_id: String,
    item_name: Option<String>,
    planned_day: Option<String>,
    status: Option<String>,
    notes: Option<String>,
}

#[derive(Debug, Serialize)]
struct PhysicalTagResponse {
    id: String,
    tag_type: String,
    external_identifier: String,
    label: Option<String>,
    bound_entity_type: String,
    bound_entity_id: String,
    notes: Option<String>,
    created_at: String,
    updated_at: String,
}

#[derive(Debug, Serialize)]
struct LocationResponse {
    id: String,
    name: String,
    location_type: String,
    parent_id: Option<String>,
    notes: Option<String>,
    created_at: String,
    updated_at: String,
}

#[derive(Debug, Deserialize)]
struct CreateItemRequest {
    name: String,
    category: Option<String>,
    subcategory: Option<String>,
    brand: Option<String>,
    size: Option<String>,
    color_primary: Option<String>,
    color_secondary: Option<String>,
    material: Option<String>,
    season: Option<String>,
    #[serde(default)]
    usage_contexts: Vec<String>,
    formality: Option<String>,
    status: Option<String>,
    lifecycle_state: Option<String>,
    current_location_id: Option<String>,
    remembered_last_used: Option<String>,
    #[serde(default)]
    recorded_use_dates: Vec<String>,
    production_date: Option<String>,
    acquired_on: Option<String>,
    purchase_price: Option<f64>,
    acquisition_source: Option<String>,
    provenance_type: Option<String>,
    care_instructions: Option<String>,
    last_cleaned_on: Option<String>,
    last_repaired_on: Option<String>,
    #[serde(default)]
    needs_repair: bool,
    condition_level: Option<String>,
    #[serde(default)]
    condition_issues: Vec<String>,
    fit_notes: Option<String>,
    alteration_notes: Option<String>,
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
struct CreateLocationRequest {
    name: String,
    location_type: String,
    parent_id: Option<String>,
    notes: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CreateTripRequest {
    name: String,
    destination: Option<String>,
    start_date: Option<String>,
    end_date: Option<String>,
    trip_type: Option<String>,
    luggage_type: Option<String>,
    notes: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MoveItemRequest {
    to_location_id: Option<String>,
    reason: Option<String>,
    notes: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CreateTripItemRequest {
    item_id: String,
    planned_day: Option<String>,
    status: Option<String>,
    notes: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CreatePhysicalTagRequest {
    tag_type: String,
    external_identifier: String,
    label: Option<String>,
    bound_entity_type: String,
    bound_entity_id: String,
    notes: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ImportItemSuggestionRequest {
    content: String,
}

#[derive(Debug, Deserialize)]
struct ResolvePhysicalTagRequest {
    tag_type: String,
    external_identifier: String,
}

#[derive(Debug, Deserialize)]
struct CreatePairingApprovalRequest {
    requested_device_name: Option<String>,
}

#[derive(Debug, Deserialize)]
struct CompletePairingRequest {
    pairing_code: String,
    display_name: String,
}

#[derive(Debug, Serialize)]
struct ErrorEnvelope {
    error: ErrorBody,
}

#[derive(Debug, Serialize)]
struct ErrorBody {
    code: &'static str,
    message: String,
    request_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    details: Option<Value>,
}

struct ApiError {
    status: StatusCode,
    code: &'static str,
    message: String,
    details: Option<Value>,
    sanitized_cause: Option<String>,
}

struct ApiJson<T>(T);

impl<S, T> FromRequest<S> for ApiJson<T>
where
    S: Send + Sync,
    T: serde::de::DeserializeOwned,
{
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        use std::error::Error;
        Json::<T>::from_request(request, state)
            .await
            .map(|Json(value)| Self(value))
            .map_err(|error| {
                let mut cause = error.source();
                let mut details = None;
                while let Some(source) = cause {
                    if let Some(path) =
                        source.downcast_ref::<serde_path_to_error::Error<serde_json::Error>>()
                        && let Some(serde_path_to_error::Segment::Map { key }) =
                            path.path().iter().next()
                    {
                        details = Some(json!({ "field": key }));
                        break;
                    }
                    cause = source.source();
                }
                if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
                    ApiError::new(
                        error.status(),
                        "REQUEST_TOO_LARGE",
                        "Request body is too large",
                    )
                } else {
                    ApiError::bad_request("INVALID_REQUEST", "Invalid JSON request".into(), details)
                }
            })
    }
}

pub fn device_router(context: AppContext, pairing: PairingRateLimit) -> Router {
    let service = context.service.clone();
    public_routes()
        .merge(device_routes().route_layer(middleware::from_fn_with_state(
            service.clone(),
            require_device,
        )))
        .merge(
            suggestion_routes().route_layer(middleware::from_fn_with_state(
                service.clone(),
                require_device,
            )),
        )
        .merge(session_bootstrap_routes())
        .merge(
            session_owner_routes()
                .route_layer(middleware::from_fn_with_state(service, require_device)),
        )
        .fallback(api_not_found)
        .with_state(ApiState {
            context,
            pairing,
            transport_kind: "https",
        })
}

pub(crate) fn loopback_router(context: AppContext, pairing: PairingRateLimit) -> Router {
    let service = context.service.clone();
    public_routes()
        .merge(
            operator_routes().route_layer(middleware::from_fn_with_state(
                service.clone(),
                require_operator,
            )),
        )
        .merge(
            suggestion_routes().route_layer(middleware::from_fn_with_state(
                service.clone(),
                require_operator_or_device,
            )),
        )
        .merge(device_routes().route_layer(middleware::from_fn_with_state(
            service.clone(),
            require_device,
        )))
        .merge(session_bootstrap_routes())
        .merge(
            session_owner_routes()
                .route_layer(middleware::from_fn_with_state(service, require_device)),
        )
        .fallback(api_not_found)
        .with_state(ApiState {
            context,
            pairing,
            transport_kind: "http",
        })
}

fn public_routes() -> Router<ApiState> {
    Router::new().route("/health", get(health_handler)).route(
        "/pairing/complete",
        post(complete_pairing_handler)
            .layer(DefaultBodyLimit::max(2048))
            .layer(middleware::from_fn(no_store)),
    )
}

fn operator_routes() -> Router<ApiState> {
    Router::new()
        .route(
            "/pairing-approvals",
            get(list_pairing_approvals_handler)
                .post(create_pairing_approval_handler)
                .layer(middleware::from_fn(no_store)),
        )
        .route("/trusted-devices", get(list_trusted_devices_handler))
        .route(
            "/trusted-devices/{id}",
            get(get_trusted_device_handler).delete(revoke_trusted_device_handler),
        )
        .route("/device-sessions", get(list_device_sessions_handler))
}

fn suggestion_routes() -> Router<ApiState> {
    Router::new()
        .route("/items/analyze-photo", post(analyze_item_photo_handler))
        .route(
            "/items/suggestion-bootstrap",
            get(item_suggestion_bootstrap_handler),
        )
        .route(
            "/items/import-suggestion",
            post(import_item_suggestion_handler),
        )
}

fn device_routes() -> Router<ApiState> {
    Router::new()
        .route("/server-info", get(server_info_handler))
        .route("/items", get(list_items_handler).post(create_item_handler))
        .route(
            "/items/{id}",
            get(get_item_handler)
                .patch(update_item_handler)
                .delete(delete_item_handler),
        )
        .route("/items/{id}/move", post(move_item_handler))
        .route("/items/{id}/movements", get(list_item_movements_handler))
        .route(
            "/items/{id}/media",
            get(list_item_media_handler).post(upload_item_media_handler),
        )
        .route(
            "/items/{id}/media/{media_id}",
            axum::routing::delete(delete_item_media_handler),
        )
        .route(
            "/locations",
            get(list_locations_handler).post(create_location_handler),
        )
        .route("/locations/{id}", get(get_location_handler))
        .route("/trips", get(list_trips_handler).post(create_trip_handler))
        .route(
            "/trips/{id}",
            get(get_trip_handler).patch(update_trip_handler),
        )
        .route(
            "/trips/{id}/items",
            get(list_trip_items_handler).post(add_trip_item_handler),
        )
        .route(
            "/trips/{id}/items/{trip_item_id}",
            axum::routing::patch(update_trip_item_handler).delete(delete_trip_item_handler),
        )
        .route("/tags", get(list_tags_handler).post(create_tag_handler))
        .route("/tags/resolve", post(resolve_tag_handler))
        .route(
            "/tags/{id}",
            get(get_tag_handler)
                .patch(update_tag_handler)
                .delete(delete_tag_handler),
        )
}

fn session_bootstrap_routes() -> Router<ApiState> {
    Router::new()
        .route(
            "/device-sessions/challenge",
            post(issue_session_challenge_handler),
        )
        .route("/device-sessions/open", post(open_device_session_handler))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(middleware::from_fn(no_store))
}

fn session_owner_routes() -> Router<ApiState> {
    Router::new()
        .route(
            "/device-sessions/{id}/heartbeat",
            post(heartbeat_device_session_handler),
        )
        .route(
            "/device-sessions/{id}/close",
            post(close_device_session_handler),
        )
}

fn bearer_token(headers: &HeaderMap) -> Result<&str, AppError> {
    let mut values = headers.get_all(header::AUTHORIZATION).iter();
    let candidate = values.next().and_then(|value| value.to_str().ok());
    if let Some((scheme, value)) = candidate.and_then(|candidate| candidate.split_once(' '))
        && scheme.eq_ignore_ascii_case("Bearer")
        && !value.is_empty()
        && !value.bytes().any(|byte| byte.is_ascii_whitespace())
        && values.next().is_none()
    {
        return Ok(value);
    }
    Err(AppError::Security(SecurityError::SessionRequired))
}

async fn require_operator(
    State(service): State<WardrobeService>,
    request: Request,
    next: Next,
) -> Response {
    if request.extensions().get::<OperatorPrincipal>().is_some() {
        return next.run(request).await;
    }
    let error = if let Ok(bearer) = bearer_token(request.headers()) {
        match service.authorize_device_session(bearer).await {
            Ok(_) => AppError::Security(SecurityError::Forbidden),
            Err(error) => error,
        }
    } else {
        AppError::Security(SecurityError::SessionRequired)
    };
    ApiError::from(error).into_response()
}

pub(crate) async fn require_device(
    State(service): State<WardrobeService>,
    mut request: Request,
    next: Next,
) -> Response {
    let bearer = match bearer_token(request.headers()) {
        Ok(bearer) => bearer,
        Err(_) if request.extensions().get::<OperatorPrincipal>().is_some() => {
            return ApiError::from(AppError::Security(SecurityError::Forbidden)).into_response();
        }
        Err(error) => return ApiError::from(error).into_response(),
    };
    let session_id = match service.authorize_device_session(bearer).await {
        Ok(session) => session.id,
        Err(error) => return ApiError::from(error).into_response(),
    };
    request
        .extensions_mut()
        .insert(DevicePrincipal { session_id });
    next.run(request).await
}

pub(crate) async fn require_operator_or_device(
    state: State<WardrobeService>,
    request: Request,
    next: Next,
) -> Response {
    if request.extensions().get::<OperatorPrincipal>().is_some() {
        return next.run(request).await;
    }
    require_device(state, request, next).await
}

pub(crate) fn forbidden_response(code: &'static str, message: &'static str) -> Response {
    ApiError::new(StatusCode::FORBIDDEN, code, message).into_response()
}

async fn api_not_found() -> ApiError {
    ApiError::not_found("ROUTE_NOT_FOUND", "API route not found", None)
}

async fn no_store(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

#[cfg(test)]
fn router(context: AppContext) -> Router {
    // Existing request/response coverage exercises handlers independently of authentication.
    public_routes()
        .merge(operator_routes())
        .merge(suggestion_routes())
        .merge(device_routes())
        .merge(session_bootstrap_routes())
        .merge(session_owner_routes())
        .with_state(ApiState {
            context,
            pairing: PairingRateLimit::default(),
            transport_kind: "http",
        })
}

async fn health_handler() -> Json<HealthResponse> {
    Json(HealthResponse { status: "ok" })
}

async fn server_info_handler(
    State(state): State<ApiState>,
) -> Result<Json<ServerInfoResponse>, ApiError> {
    let health = state
        .context
        .service
        .health()
        .await
        .map_err(ApiError::from)?;
    Ok(Json(ServerInfoResponse {
        application: "MyWardrobeHelper",
        version: env!("CARGO_PKG_VERSION"),
        item_count: health.item_count,
        location_count: health.location_count,
        trip_count: health.trip_count,
    }))
}

async fn list_items_handler(
    Query(query): Query<ItemFilterQuery>,
    State(state): State<ApiState>,
) -> Result<Json<ItemsListResponse>, ApiError> {
    let items = state
        .context
        .service
        .list_items_filtered(ItemFilter {
            query: query.q,
            category: query.category,
            brand: query.brand,
            season: query.season,
            current_location_id: query.current_location_id,
            status: query.status,
        })
        .await
        .map_err(ApiError::from)?;

    Ok(Json(ItemsListResponse {
        items: items.into_iter().map(ItemResponse::from).collect(),
    }))
}

async fn create_item_handler(
    State(state): State<ApiState>,
    ApiJson(request): ApiJson<CreateItemRequest>,
) -> Result<(StatusCode, Json<ItemResponse>), ApiError> {
    let item = state
        .context
        .service
        .create_item(NewItem {
            name: request.name,
            category: request.category,
            subcategory: request.subcategory,
            brand: request.brand,
            size: request.size,
            color_primary: request.color_primary,
            color_secondary: request.color_secondary,
            material: request.material,
            season: request.season,
            usage_contexts: request.usage_contexts,
            formality: request.formality,
            status: request.status,
            lifecycle_state: request.lifecycle_state,
            current_location_id: request.current_location_id,
            remembered_last_used: request.remembered_last_used,
            recorded_use_dates: request.recorded_use_dates,
            production_date: request.production_date,
            acquired_on: request.acquired_on,
            purchase_price: request.purchase_price,
            acquisition_source: request.acquisition_source,
            provenance_type: request.provenance_type,
            care_instructions: request.care_instructions,
            last_cleaned_on: request.last_cleaned_on,
            last_repaired_on: request.last_repaired_on,
            needs_repair: request.needs_repair,
            condition_level: request.condition_level,
            condition_issues: request.condition_issues,
            fit_notes: request.fit_notes,
            alteration_notes: request.alteration_notes,
            notes: request.notes,
        })
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::CREATED, Json(ItemResponse::from(item))))
}

async fn get_item_handler(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Json<ItemResponse>, ApiError> {
    let item = state
        .context
        .service
        .get_item(&id)
        .await?
        .ok_or(ITEM_MISSING)
        .map_err(|error| ApiError::from(error).with_resource_ids(&[("item_id", &id)]))?;

    Ok(Json(ItemResponse::from(item)))
}

async fn update_item_handler(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<PatchItemRequest>,
) -> Result<Json<ItemResponse>, ApiError> {
    let updated = state
        .context
        .service
        .patch_item(&id, request)
        .await
        .map_err(|error| ApiError::from(error).with_resource_ids(&[("item_id", &id)]))?;

    Ok(Json(ItemResponse::from(updated)))
}

async fn delete_item_handler(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    state
        .context
        .service
        .delete_item(&id)
        .await
        .map_err(item_related_error(&id))?;

    Ok(StatusCode::NO_CONTENT)
}

async fn move_item_handler(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<MoveItemRequest>,
) -> Result<Json<MovementResponse>, ApiError> {
    let result = state
        .context
        .service
        .move_item(
            &id,
            MoveItemInput {
                to_location_id: request.to_location_id,
                reason: request.reason,
                notes: request.notes,
            },
        )
        .await
        .map_err(item_related_error(&id))?;

    Ok(Json(MovementResponse::from(result.movement)))
}

async fn list_item_movements_handler(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Json<MovementsListResponse>, ApiError> {
    let movements = state
        .context
        .service
        .get_item_movements(&id)
        .await
        .map_err(item_related_error(&id))?;

    Ok(Json(MovementsListResponse {
        movements: movements.into_iter().map(MovementResponse::from).collect(),
    }))
}

async fn list_item_media_handler(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Response, ApiError> {
    let list = state
        .context
        .service
        .item_media_listing(&id)
        .await
        .map_err(item_related_error(&id))?;
    let body = media_transport::list_body(list);
    Ok((
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response())
}

async fn upload_item_media_handler(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    request: Request,
) -> Result<Response, ApiError> {
    let service = &state.context.service;
    service
        .get_item(&id)
        .await?
        .ok_or(ITEM_MISSING)
        .map_err(item_related_error(&id))?;
    let storage = MediaStorage::new(state.context.layout.root.clone());
    let upload = media_transport::item_upload(request, &storage, &id, None)
        .await
        .map_err(ApiError::from)?;
    let result = service
        .attach_staged_media(&id, upload.files, upload.caption)
        .await
        .map_err(item_related_error(&id))?;
    created_media_response(result)
}

fn created_media_response(
    result: crate::services::AttachedMediaBatch,
) -> Result<Response, ApiError> {
    let metadata = result
        .media
        .into_iter()
        .map(media_metadata_prefix)
        .collect::<Result<Vec<_>, AppError>>()?;
    let body = media_transport::created_body(metadata, result.caption);
    Ok((
        StatusCode::CREATED,
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response())
}

fn media_metadata_prefix(media: ItemMedia) -> AppResult<Vec<u8>> {
    let mut object = serde_json::to_value(ItemMediaResponse::from(media))
        .map_err(|_| AppError::config("serialize media metadata"))?;
    object
        .as_object_mut()
        .expect("item media serializes as an object")
        .remove("caption");
    let mut prefix =
        serde_json::to_vec(&object).map_err(|_| AppError::config("encode media metadata"))?;
    prefix.pop();
    prefix.extend_from_slice(b",\"caption\":");
    Ok(prefix)
}

async fn delete_item_media_handler(
    State(state): State<ApiState>,
    Path((id, media_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    state
        .context
        .service
        .delete_item_media(&id, &media_id)
        .await
        .map_err(item_media_related_error(&id, &media_id))?;

    Ok(StatusCode::NO_CONTENT)
}

const ANALYSIS_UPLOAD_DEADLINE: Duration = Duration::from_secs(60);

async fn analyze_item_photo_handler(
    State(state): State<ApiState>,
    request: Request,
) -> Result<Json<ItemPhotoAnalysisResponse>, ApiError> {
    let suggestion =
        analyze_item_photo_request(&state.context, request, ANALYSIS_UPLOAD_DEADLINE).await?;
    Ok(Json(ItemPhotoAnalysisResponse { suggestion }))
}

async fn analyze_item_photo_request(
    context: &AppContext,
    request: Request,
    upload_deadline: Duration,
) -> AppResult<ItemPhotoAnalysisSuggestion> {
    let service = &context.service;
    let permit = service.try_begin_photo_analysis()?;
    let storage = MediaStorage::new(context.layout.root.clone());
    let upload = tokio::select! {
        biased;
        _ = permit.wait_for_shutdown() => return Err(AnalysisError::Unavailable.into()),
        upload = tokio::time::timeout(
            upload_deadline,
            media_transport::analysis_upload(request, &storage),
        ) => upload.map_err(|_| AnalysisError::Timeout)??,
    };
    service.analyze_staged_item_photo(upload, permit).await
}

async fn item_suggestion_bootstrap_handler(
    State(state): State<ApiState>,
) -> Result<Json<ItemSuggestionBootstrapResponse>, ApiError> {
    Ok(Json(ItemSuggestionBootstrapResponse {
        format: state.context.service.item_suggestion_format(),
        prompt: state.context.service.item_suggestion_bootstrap_prompt(),
    }))
}

async fn import_item_suggestion_handler(
    State(state): State<ApiState>,
    ApiJson(request): ApiJson<ImportItemSuggestionRequest>,
) -> Result<Json<ItemPhotoAnalysisResponse>, ApiError> {
    let suggestion = state
        .context
        .service
        .import_external_item_suggestion(&request.content)
        .map_err(ApiError::from)?;

    Ok(Json(ItemPhotoAnalysisResponse { suggestion }))
}

async fn list_locations_handler(
    State(state): State<ApiState>,
) -> Result<Json<LocationsListResponse>, ApiError> {
    let locations = state
        .context
        .service
        .list_locations()
        .await
        .map_err(ApiError::from)?;

    Ok(Json(LocationsListResponse {
        locations: locations.into_iter().map(LocationResponse::from).collect(),
    }))
}

async fn create_location_handler(
    State(state): State<ApiState>,
    ApiJson(request): ApiJson<CreateLocationRequest>,
) -> Result<(StatusCode, Json<LocationResponse>), ApiError> {
    let location = state
        .context
        .service
        .create_location(NewLocation {
            name: request.name,
            location_type: request.location_type,
            parent_id: request.parent_id,
            notes: request.notes,
        })
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::CREATED, Json(LocationResponse::from(location))))
}

async fn get_location_handler(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Json<LocationResponse>, ApiError> {
    let location = state
        .context
        .service
        .get_location(&id)
        .await?
        .ok_or(LOCATION_MISSING)
        .map_err(|error| ApiError::from(error).with_resource_ids(&[("location_id", &id)]))?;

    Ok(Json(LocationResponse::from(location)))
}

async fn list_trips_handler(
    State(state): State<ApiState>,
) -> Result<Json<TripsListResponse>, ApiError> {
    let trips = state
        .context
        .service
        .list_trips()
        .await
        .map_err(ApiError::from)?;

    Ok(Json(TripsListResponse {
        trips: trips.into_iter().map(TripResponse::from).collect(),
    }))
}

async fn create_trip_handler(
    State(state): State<ApiState>,
    ApiJson(request): ApiJson<CreateTripRequest>,
) -> Result<(StatusCode, Json<TripResponse>), ApiError> {
    let trip = state
        .context
        .service
        .create_trip(NewTrip {
            name: request.name,
            destination: request.destination,
            start_date: request.start_date,
            end_date: request.end_date,
            trip_type: request.trip_type,
            luggage_type: request.luggage_type,
            notes: request.notes,
        })
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::CREATED, Json(TripResponse::from(trip))))
}

async fn get_trip_handler(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Json<TripResponse>, ApiError> {
    let trip = state
        .context
        .service
        .get_trip(&id)
        .await?
        .ok_or(TRIP_MISSING)
        .map_err(|error| ApiError::from(error).with_resource_ids(&[("trip_id", &id)]))?;

    Ok(Json(TripResponse::from(trip)))
}

async fn update_trip_handler(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<PatchTripRequest>,
) -> Result<Json<TripResponse>, ApiError> {
    let updated = state
        .context
        .service
        .patch_trip(&id, request)
        .await
        .map_err(|error| ApiError::from(error).with_resource_ids(&[("trip_id", &id)]))?;

    Ok(Json(TripResponse::from(updated)))
}

async fn list_trip_items_handler(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Json<TripItemsListResponse>, ApiError> {
    let trip_items = state
        .context
        .service
        .list_trip_items(&id)
        .await
        .map_err(trip_related_error(&id))?;

    Ok(Json(TripItemsListResponse {
        trip_items: trip_items.into_iter().map(TripItemResponse::from).collect(),
    }))
}

async fn add_trip_item_handler(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<CreateTripItemRequest>,
) -> Result<(StatusCode, Json<TripItemResponse>), ApiError> {
    let trip_item = state
        .context
        .service
        .add_trip_item(
            &id,
            NewTripItem {
                item_id: request.item_id,
                planned_day: request.planned_day,
                status: request.status,
                notes: request.notes,
            },
        )
        .await
        .map_err(trip_related_error(&id))?;

    Ok((StatusCode::CREATED, Json(TripItemResponse::from(trip_item))))
}

async fn update_trip_item_handler(
    State(state): State<ApiState>,
    Path((id, trip_item_id)): Path<(String, String)>,
    ApiJson(request): ApiJson<PatchTripItemRequest>,
) -> Result<Json<TripItemResponse>, ApiError> {
    let trip_item = state
        .context
        .service
        .patch_trip_item(&id, &trip_item_id, request)
        .await
        .map_err(|error| {
            ApiError::from(error)
                .with_resource_ids(&[("trip_id", &id), ("trip_item_id", &trip_item_id)])
        })?;

    Ok(Json(TripItemResponse::from(trip_item)))
}

async fn delete_trip_item_handler(
    State(state): State<ApiState>,
    Path((id, trip_item_id)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    state
        .context
        .service
        .remove_trip_item(&id, &trip_item_id)
        .await
        .map_err(|error| {
            ApiError::from(error)
                .with_resource_ids(&[("trip_id", &id), ("trip_item_id", &trip_item_id)])
        })?;

    Ok(StatusCode::NO_CONTENT)
}

async fn list_tags_handler(
    State(state): State<ApiState>,
) -> Result<Json<PhysicalTagsListResponse>, ApiError> {
    let tags = state
        .context
        .service
        .list_physical_tags()
        .await
        .map_err(ApiError::from)?;

    Ok(Json(PhysicalTagsListResponse {
        tags: tags.into_iter().map(PhysicalTagResponse::from).collect(),
    }))
}

async fn create_tag_handler(
    State(state): State<ApiState>,
    ApiJson(request): ApiJson<CreatePhysicalTagRequest>,
) -> Result<(StatusCode, Json<PhysicalTagResponse>), ApiError> {
    let tag = state
        .context
        .service
        .register_physical_tag(NewPhysicalTag {
            tag_type: request.tag_type,
            external_identifier: request.external_identifier,
            label: request.label,
            bound_entity_type: request.bound_entity_type,
            bound_entity_id: request.bound_entity_id,
            notes: request.notes,
        })
        .await
        .map_err(ApiError::from)?;

    Ok((StatusCode::CREATED, Json(PhysicalTagResponse::from(tag))))
}

async fn get_tag_handler(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Json<PhysicalTagResponse>, ApiError> {
    let tag = state
        .context
        .service
        .get_physical_tag(&id)
        .await?
        .ok_or(TAG_MISSING)
        .map_err(|error| ApiError::from(error).with_resource_ids(&[("tag_id", &id)]))?;

    Ok(Json(PhysicalTagResponse::from(tag)))
}

async fn update_tag_handler(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<PatchPhysicalTagRequest>,
) -> Result<Json<PhysicalTagResponse>, ApiError> {
    let updated = state
        .context
        .service
        .patch_physical_tag(&id, request)
        .await
        .map_err(|error| ApiError::from(error).with_resource_ids(&[("tag_id", &id)]))?;

    Ok(Json(PhysicalTagResponse::from(updated)))
}

async fn delete_tag_handler(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    state
        .context
        .service
        .delete_physical_tag(&id)
        .await
        .map_err(ApiError::from)?;

    Ok(StatusCode::NO_CONTENT)
}

async fn resolve_tag_handler(
    State(state): State<ApiState>,
    ApiJson(request): ApiJson<ResolvePhysicalTagRequest>,
) -> Result<Json<ResolvedPhysicalTagResponse>, ApiError> {
    let tag_type = request.tag_type.clone();
    let external_identifier = request.external_identifier.clone();
    let resolved = state
        .context
        .service
        .resolve_physical_tag(ResolvePhysicalTagInput {
            tag_type,
            external_identifier,
        })
        .await?
        .ok_or(TAG_MISSING)
        .map_err(|error| {
            ApiError::from(error).with_resource_ids(&[
                ("tag_type", &request.tag_type),
                ("external_identifier", &request.external_identifier),
            ])
        })?;

    Ok(Json(ResolvedPhysicalTagResponse::from(resolved)))
}

async fn list_pairing_approvals_handler(
    State(state): State<ApiState>,
) -> Result<Json<PairingApprovalsListResponse>, ApiError> {
    let approvals = state
        .context
        .service
        .list_pairing_approvals()
        .await
        .map_err(ApiError::from)?;

    Ok(Json(PairingApprovalsListResponse {
        approvals: approvals
            .into_iter()
            .map(PairingApprovalResponse::from)
            .collect(),
    }))
}

async fn create_pairing_approval_handler(
    State(state): State<ApiState>,
    ApiJson(request): ApiJson<CreatePairingApprovalRequest>,
) -> Result<(StatusCode, Json<IssuedPairingApprovalResponse>), ApiError> {
    let mut approval = state
        .context
        .service
        .create_pairing_approval(NewPairingApproval {
            requested_device_name: request.requested_device_name,
        })
        .await
        .map_err(ApiError::from)?;

    Ok((
        StatusCode::CREATED,
        Json(IssuedPairingApprovalResponse {
            pairing_code: std::mem::take(&mut approval.pairing_code),
            approval: approval.into(),
        }),
    ))
}

async fn complete_pairing_handler(
    State(state): State<ApiState>,
    peer: Option<axum::Extension<ConnectInfo<SocketAddr>>>,
    ApiJson(request): ApiJson<CompletePairingRequest>,
) -> Response {
    let peer = match request_peer(peer) {
        Ok(peer) => peer,
        Err(error) => return error.into_response(),
    };
    let attempt = match state.pairing.reserve(peer) {
        Ok(attempt) => attempt,
        Err(wait) => return rate_limited(wait).into_response(),
    };
    let bundle = state
        .context
        .service
        .complete_pairing(CompletePairingInput {
            pairing_code: request.pairing_code,
            display_name: request.display_name,
        })
        .await;
    if matches!(
        &bundle,
        Err(AppError::PairingInvalid | AppError::InvalidField { .. })
    ) {
        attempt.retain();
    }
    match bundle {
        Ok(bundle) => (
            StatusCode::CREATED,
            Json(TrustedDeviceBundleResponse::from(bundle)),
        )
            .into_response(),
        Err(error) => ApiError::from(error).into_response(),
    }
}

fn request_peer(peer: Option<Extension<ConnectInfo<SocketAddr>>>) -> Result<IpAddr, ApiError> {
    peer.map(|Extension(ConnectInfo(peer))| peer.ip())
        .ok_or_else(|| {
            ApiError::new(
                StatusCode::FORBIDDEN,
                "FORBIDDEN",
                "The connection peer is unavailable.",
            )
        })
}

fn rate_limited(wait: Duration) -> impl IntoResponse {
    let seconds = wait
        .as_secs()
        .saturating_add(u64::from(wait.subsec_nanos() > 0))
        .max(1);
    (
        [(header::RETRY_AFTER, HeaderValue::from(seconds))],
        ApiError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "RATE_LIMITED",
            "Too many recent attempts. Try again later.",
        ),
    )
}

async fn issue_session_challenge_handler(
    State(state): State<ApiState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    ApiJson(request): ApiJson<SessionChallengeRequest>,
) -> Result<Json<SessionChallengeResponse>, Response> {
    let peer = request_peer(peer).map_err(IntoResponse::into_response)?;
    let ticket = state
        .pairing
        .reserve_challenge(peer)
        .map_err(|wait| rate_limited(wait).into_response())?;
    let result = state
        .context
        .service
        .issue_session_challenge(&request.device_id)
        .await;
    if matches!(
        &result,
        Ok(_) | Err(AppError::Security(_) | AppError::InvalidField { .. })
    ) {
        ticket.retain();
    }
    result
        .map(Json)
        .map_err(|error| ApiError::from(error).into_response())
}

async fn open_device_session_handler(
    State(state): State<ApiState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    ApiJson(body): ApiJson<Value>,
) -> Result<(StatusCode, Json<DeviceSessionLease>), Response> {
    let peer = request_peer(peer).map_err(IntoResponse::into_response)?;
    let ticket = state
        .pairing
        .reserve_proof(peer)
        .map_err(|wait| rate_limited(wait).into_response())?;
    let result = open_device_session(&state, body).await;
    if matches!(&result, Err(error) if error.status.is_client_error()) {
        ticket.retain();
    }
    result
        .map(|lease| (StatusCode::CREATED, Json(lease)))
        .map_err(IntoResponse::into_response)
}

async fn open_device_session(
    state: &ApiState,
    body: Value,
) -> Result<DeviceSessionLease, ApiError> {
    if body
        .get("certificate_pem")
        .and_then(Value::as_str)
        .is_some()
        && body.get("challenge").is_none()
        && body.get("signature_der_hex").is_none()
    {
        return Err(AppError::Security(SecurityError::RepairRequired).into());
    }
    let request: OpenDeviceSessionRequest =
        serde_path_to_error::deserialize(body).map_err(|error| {
            let details = error.path().iter().next().and_then(|field| match field {
                serde_path_to_error::Segment::Map { key } => Some(json!({ "field": key })),
                _ => None,
            });
            ApiError::bad_request(
                "INVALID_REQUEST",
                "Invalid session proof request".into(),
                details,
            )
        })?;
    if request.transport_kind != state.transport_kind {
        return Err(AppError::invalid_field(
            "transport_kind",
            "Transport does not match the device listener.",
        )
        .into());
    }
    state
        .context
        .service
        .open_device_session(request)
        .await
        .map_err(ApiError::from)
}

#[derive(Deserialize)]
struct CloseDeviceSessionRequest {
    reason: String,
}

async fn heartbeat_device_session_handler(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Extension(principal): Extension<DevicePrincipal>,
    headers: HeaderMap,
    ApiJson(_): ApiJson<RefreshDeviceSessionRequest>,
) -> Result<Json<DeviceSessionResponse>, ApiError> {
    if id != principal.session_id {
        return Err(AppError::Security(SecurityError::Forbidden).into());
    }
    let bearer = bearer_token(&headers)?;
    let session = state
        .context
        .service
        .heartbeat_device_session(&id, bearer)
        .await?;
    Ok(Json(session.into()))
}

async fn close_device_session_handler(
    State(state): State<ApiState>,
    Path(id): Path<String>,
    Extension(principal): Extension<DevicePrincipal>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<CloseDeviceSessionRequest>,
) -> Result<StatusCode, ApiError> {
    if id != principal.session_id {
        return Err(AppError::Security(SecurityError::Forbidden).into());
    }
    let bearer = bearer_token(&headers)?;
    state
        .context
        .service
        .close_authorized_device_session(&id, bearer, &request.reason)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn revoke_trusted_device_handler(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    state
        .context
        .service
        .revoke_trusted_device(&id)
        .await?
        .ok_or_else(|| {
            ApiError::not_found(
                "TRUSTED_DEVICE_NOT_FOUND",
                "Trusted device not found",
                Some(json!({ "device_id": id })),
            )
        })?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_trusted_devices_handler(
    State(state): State<ApiState>,
) -> Result<Json<TrustedDevicesListResponse>, ApiError> {
    let devices = state
        .context
        .service
        .list_trusted_devices()
        .await
        .map_err(ApiError::from)?;

    Ok(Json(TrustedDevicesListResponse {
        devices: devices
            .into_iter()
            .map(TrustedDeviceResponse::from)
            .collect(),
    }))
}

async fn get_trusted_device_handler(
    State(state): State<ApiState>,
    Path(id): Path<String>,
) -> Result<Json<TrustedDeviceResponse>, ApiError> {
    let device = state
        .context
        .service
        .get_trusted_device(&id)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| {
            ApiError::not_found(
                "TRUSTED_DEVICE_NOT_FOUND",
                "Trusted device not found",
                Some(json!({ "device_id": id })),
            )
        })?;

    Ok(Json(TrustedDeviceResponse::from(device)))
}

async fn list_device_sessions_handler(
    State(state): State<ApiState>,
) -> Result<Json<DeviceSessionsListResponse>, ApiError> {
    let sessions = state
        .context
        .service
        .list_device_sessions()
        .await
        .map_err(ApiError::from)?;

    Ok(Json(DeviceSessionsListResponse {
        sessions: sessions
            .into_iter()
            .map(DeviceSessionResponse::from)
            .collect(),
    }))
}

impl ItemResponse {
    fn from_domain(item: Item) -> Self {
        Self {
            id: item.id,
            name: item.name,
            category: item.category,
            subcategory: item.subcategory,
            brand: item.brand,
            size: item.size,
            color_primary: item.color_primary,
            color_secondary: item.color_secondary,
            material: item.material,
            season: item.season,
            usage_contexts: item.usage_contexts,
            formality: item.formality,
            status: item.status,
            lifecycle_state: item.lifecycle_state,
            current_location_id: item.current_location_id,
            remembered_last_used: item.remembered_last_used,
            recorded_use_dates: item.recorded_use_dates,
            last_used_on: item.last_used_on,
            wear_count: item.wear_count,
            production_date: item.production_date,
            acquired_on: item.acquired_on,
            purchase_price: item.purchase_price,
            cost_per_wear: item.cost_per_wear,
            acquisition_source: item.acquisition_source,
            provenance_type: item.provenance_type,
            care_instructions: item.care_instructions,
            last_cleaned_on: item.last_cleaned_on,
            last_repaired_on: item.last_repaired_on,
            needs_repair: item.needs_repair,
            condition_level: item.condition_level,
            condition_issues: item.condition_issues,
            fit_notes: item.fit_notes,
            alteration_notes: item.alteration_notes,
            notes: item.notes,
            created_at: item.created_at,
            updated_at: item.updated_at,
        }
    }
}

impl From<Item> for ItemResponse {
    fn from(value: Item) -> Self {
        Self::from_domain(value)
    }
}

impl From<ItemMedia> for ItemMediaResponse {
    fn from(value: ItemMedia) -> Self {
        Self {
            id: value.id,
            item_id: value.item_id,
            media_kind: value.media_kind,
            relative_file_path: value.relative_file_path,
            original_filename: value.original_filename,
            mime_type: value.mime_type,
            file_size_bytes: value.file_size_bytes,
            duration_ms: value.duration_ms,
            width: value.width,
            height: value.height,
            caption: value.caption,
            sort_order: value.sort_order,
            created_at: value.created_at,
        }
    }
}

impl From<Movement> for MovementResponse {
    fn from(value: Movement) -> Self {
        Self {
            id: value.id,
            item_id: value.item_id,
            from_location_id: value.from_location_id,
            to_location_id: value.to_location_id,
            reason: value.reason,
            notes: value.notes,
            moved_at: value.moved_at,
        }
    }
}

impl From<Trip> for TripResponse {
    fn from(value: Trip) -> Self {
        Self {
            id: value.id,
            name: value.name,
            destination: value.destination,
            start_date: value.start_date,
            end_date: value.end_date,
            trip_type: value.trip_type,
            luggage_type: value.luggage_type,
            notes: value.notes,
            created_at: value.created_at,
            updated_at: value.updated_at,
        }
    }
}

impl From<TripItem> for TripItemResponse {
    fn from(value: TripItem) -> Self {
        Self {
            id: value.id,
            trip_id: value.trip_id,
            item_id: value.item_id,
            item_name: value.item_name,
            planned_day: value.planned_day,
            status: value.status,
            notes: value.notes,
        }
    }
}

impl From<PhysicalTag> for PhysicalTagResponse {
    fn from(value: PhysicalTag) -> Self {
        Self {
            id: value.id,
            tag_type: value.tag_type,
            external_identifier: value.external_identifier,
            label: value.label,
            bound_entity_type: value.bound_entity_type,
            bound_entity_id: value.bound_entity_id,
            notes: value.notes,
            created_at: value.created_at,
            updated_at: value.updated_at,
        }
    }
}

impl From<ResolvedPhysicalTag> for ResolvedPhysicalTagResponse {
    fn from(value: ResolvedPhysicalTag) -> Self {
        Self {
            tag: PhysicalTagResponse::from(value.tag),
            entity_name: value.entity_name,
        }
    }
}

impl From<PairingApproval> for PairingApprovalResponse {
    fn from(value: PairingApproval) -> Self {
        Self {
            id: value.id,
            requested_device_name: value.requested_device_name,
            status: value.status,
            expires_at: value.expires_at,
            consumed_at: value.consumed_at,
            created_at: value.created_at,
        }
    }
}

impl From<TrustedDevice> for TrustedDeviceResponse {
    fn from(value: TrustedDevice) -> Self {
        Self {
            id: value.id,
            display_name: value.display_name,
            certificate_pem: value.certificate_pem,
            certificate_fingerprint_sha256: value.certificate_fingerprint_sha256,
            status: value.status,
            paired_at: value.paired_at,
            last_seen_at: value.last_seen_at,
            revoked_at: value.revoked_at,
            notes: value.notes,
        }
    }
}

impl From<TrustedDeviceBundle> for TrustedDeviceBundleResponse {
    fn from(value: TrustedDeviceBundle) -> Self {
        Self {
            device: TrustedDeviceResponse::from(value.device),
            certificate_pem: value.certificate_pem,
            private_key_pem: value.private_key_pem,
            ca_certificate_pem: value.ca_certificate_pem,
        }
    }
}

impl From<DeviceSession> for DeviceSessionResponse {
    fn from(value: DeviceSession) -> Self {
        Self {
            id: value.id,
            device_id: value.device_id,
            status: value.status,
            transport_kind: value.transport_kind,
            transport_address: value.transport_address,
            started_at: value.started_at,
            last_heartbeat_at: value.last_heartbeat_at,
            expires_at: value.expires_at,
            ended_at: value.ended_at,
            end_reason: value.end_reason,
        }
    }
}

impl From<Location> for LocationResponse {
    fn from(value: Location) -> Self {
        Self {
            id: value.id,
            name: value.name,
            location_type: value.location_type,
            parent_id: value.parent_id,
            notes: value.notes,
            created_at: value.created_at,
            updated_at: value.updated_at,
        }
    }
}

impl ApiError {
    fn bad_request(code: &'static str, message: String, details: Option<Value>) -> Self {
        Self {
            details,
            ..Self::new(StatusCode::BAD_REQUEST, code, message)
        }
    }

    fn not_found(code: &'static str, message: &'static str, details: Option<Value>) -> Self {
        Self {
            details,
            ..Self::new(StatusCode::NOT_FOUND, code, message)
        }
    }

    fn with_resource_ids(mut self, ids: &[(&str, &str)]) -> Self {
        if (self.status == StatusCode::NOT_FOUND || self.code == "USE_MOVE_ENDPOINT")
            && let Some(details) = self
                .details
                .get_or_insert_with(|| json!({}))
                .as_object_mut()
        {
            for (key, id) in ids {
                details.insert((*key).into(), json!(id));
            }
        }
        self
    }
}

fn item_related_error(item_id: &str) -> impl Fn(AppError) -> ApiError + '_ {
    move |error| ApiError::from(error).with_resource_ids(&[("item_id", item_id)])
}

fn item_media_related_error<'a>(
    item_id: &'a str,
    media_id: &'a str,
) -> impl Fn(AppError) -> ApiError + 'a {
    move |error| {
        let response = ApiError::from(error);
        match response.code {
            "ITEM_MEDIA_NOT_FOUND" => {
                response.with_resource_ids(&[("item_id", item_id), ("media_id", media_id)])
            }
            _ => response.with_resource_ids(&[("item_id", item_id)]),
        }
    }
}

fn trip_related_error(trip_id: &str) -> impl Fn(AppError) -> ApiError + '_ {
    move |error| ApiError::from(error).with_resource_ids(&[("trip_id", trip_id)])
}

impl ApiError {
    fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            details: None,
            sanitized_cause: None,
        }
    }
}

pub(crate) fn media_error_response(error: AppError) -> Response {
    ApiError::from(error).into_response()
}

impl From<AppError> for ApiError {
    fn from(value: AppError) -> Self {
        let status = value.http_status();
        let sanitized_cause = value.sanitized_cause();
        let (code, message, details) = value.public_parts();
        Self {
            status,
            code,
            message,
            details,
            sanitized_cause,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let request_id = crate::infra::next_request_id("http");
        let mut response = (
            self.status,
            [("x-request-id", request_id.clone())],
            Json(ErrorEnvelope {
                error: ErrorBody {
                    code: self.code,
                    message: self.message,
                    request_id,
                    details: self.details,
                },
            }),
        )
            .into_response();
        response.extensions_mut().insert(ResponseLogContext {
            error_code: self.code.to_string(),
            sanitized_cause: self.sanitized_cause,
        });
        response
    }
}

#[cfg(test)]
mod tests {
    use std::env;
    use std::fs;
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use serde_json::{Value, json};
    use tower::ServiceExt;

    use crate::app::AppLayout;
    use crate::app::{AppContext, init_app, open_context};
    use crate::config::{AppConfig, DEFAULT_HOST, DEFAULT_PORT};
    use crate::infra::MediaStorage;
    use crate::infra::{CodexItemAnalyzer, TrustedDeviceAuthority};
    use crate::repositories::SqliteWardrobeRepository;
    use crate::services::WardrobeService;

    use super::*;

    const TEST_JPEG: &[u8] = include_bytes!("../../tests/fixtures/media/swatch.jpg");
    const TEST_PNG: &[u8] = include_bytes!("../../tests/fixtures/media/swatch.png");

    fn media_fixture_request(boundary: &str, caption: Option<&str>) -> Vec<u8> {
        let mut body = Vec::new();
        if let Some(caption) = caption {
            body.extend_from_slice(format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"caption\"\r\n\r\n{caption}\r\n"
            ).as_bytes());
        }
        body.extend_from_slice(format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"coat.jpg\"\r\nContent-Type: image/jpeg\r\n\r\n"
        ).as_bytes());
        body.extend_from_slice(TEST_JPEG);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        body
    }

    #[tokio::test]
    async fn contract_router_matches_declared_operations() {
        let sandbox = ApiSandbox::new();
        let app = router(sandbox.context().await);
        let spec: Value = serde_json::from_str(include_str!("../../openapi/openapi.json")).unwrap();
        let mut reserved = std::collections::BTreeMap::new();
        for (path, operations) in spec["paths"].as_object().unwrap() {
            let uri = path
                .replace("{id}", "example")
                .replace("{media_id}", "media-example")
                .replace("{trip_item_id}", "entry-example");
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("OPTIONS")
                        .uri(uri)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            for (method, op) in operations.as_object().unwrap() {
                if let Some(task) = op.get("x-runtime-task") {
                    reserved.insert(
                        format!("{} {path}", method.to_uppercase()),
                        task.as_str().unwrap(),
                    );
                }
            }
            let mut methods: Vec<_> = operations
                .as_object()
                .unwrap()
                .iter()
                .filter(|(_, op)| op.get("x-runtime-task").is_none())
                .map(|(method, _)| method.to_uppercase())
                .collect();
            if methods.is_empty() {
                assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
                continue;
            }
            assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED, "{path}");
            let mut allowed: Vec<_> = response.headers()["allow"]
                .to_str()
                .unwrap()
                .split(',')
                .map(str::trim)
                .filter(|m| *m != "HEAD")
                .collect();
            methods.sort();
            allowed.sort();
            assert_eq!(allowed, methods, "{path}");
        }
        assert!(
            reserved.is_empty(),
            "pending route implementations: {reserved:?}"
        );
    }

    #[tokio::test]
    async fn contract_validation_error_has_field_and_correlation_id() {
        let sandbox = ApiSandbox::new();
        let app = router(sandbox.context().await);
        for (method, path, body) in [
            ("POST", "/items", r#"{"name":" "}"#),
            ("PATCH", "/items/example", r#"{"name":null}"#),
        ] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method(method)
                        .uri(path)
                        .header("content-type", "application/json")
                        .body(Body::from(body))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
            let id = response.headers()["x-request-id"]
                .to_str()
                .unwrap()
                .to_string();
            let body = to_json(response.into_body()).await;
            assert_eq!(body["error"]["request_id"], id);
            assert_eq!(body["error"]["code"], "INVALID_REQUEST");
            assert_eq!(body["error"]["details"]["field"], "name");
        }
    }

    #[tokio::test]
    async fn public_health_contains_only_liveness() {
        let sandbox = ApiSandbox::new();
        let app = router(sandbox.context().await);

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("health response");

        assert_eq!(response.status(), StatusCode::OK);

        let body = to_json(response.into_body()).await;
        assert_eq!(body, json!({ "status": "ok" }));
    }

    #[tokio::test]
    async fn server_info_endpoint_returns_runtime_details() {
        let sandbox = ApiSandbox::new();
        let app = router(sandbox.context().await);

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/server-info")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("server-info response");

        assert_eq!(response.status(), StatusCode::OK);

        let body = to_json(response.into_body()).await;
        assert_eq!(body["application"], "MyWardrobeHelper");
        assert_eq!(body["item_count"], 0);
        for internal in [
            "data_dir",
            "database_file",
            "bind_url",
            "local_url",
            "lan_url",
        ] {
            assert!(body.get(internal).is_none());
        }
    }

    #[tokio::test]
    async fn item_routes_support_create_list_and_get() {
        let sandbox = ApiSandbox::new();
        let app = router(sandbox.context().await);

        let create_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/items")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "name": "Travel Blazer",
                            "category": "Outerwear",
                            "brand": "Example",
                            "usage_contexts": ["summer", "tennis"],
                            "lifecycle_state": "active",
                            "recorded_use_dates": ["2026-05-01", "2026-05-10"],
                            "purchase_price": 200.0,
                            "provenance_type": "bought-new",
                            "condition_level": "good",
                            "condition_issues": ["minor fading"],
                            "needs_repair": false
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .expect("create item response");

        assert_eq!(create_response.status(), StatusCode::CREATED);
        let created_item = to_json(create_response.into_body()).await;
        let item_id = created_item["id"].as_str().unwrap().to_string();
        assert_eq!(created_item["usage_contexts"][0], "summer");
        assert_eq!(created_item["wear_count"], 2);
        assert_eq!(created_item["cost_per_wear"], 100.0);
        assert_eq!(created_item["condition_issues"][0], "minor fading");

        let list_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/items")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("list items response");
        assert_eq!(list_response.status(), StatusCode::OK);
        let list_body = to_json(list_response.into_body()).await;
        assert_eq!(list_body["items"][0]["name"], "Travel Blazer");

        let get_response = app
            .oneshot(
                Request::builder()
                    .uri(format!("/items/{item_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("get item response");
        assert_eq!(get_response.status(), StatusCode::OK);
        let get_body = to_json(get_response.into_body()).await;
        assert_eq!(get_body["id"], item_id);
        assert_eq!(get_body["lifecycle_state"], "active");
    }

    #[tokio::test]
    async fn item_list_supports_filter_query_params() {
        let sandbox = ApiSandbox::new();
        let app = router(sandbox.context().await);

        for body in [
            json!({
                "name": "Summer Blazer",
                "category": "Outerwear",
                "brand": "Example",
                "season": "Summer",
                "status": "ready"
            }),
            json!({
                "name": "Winter Coat",
                "category": "Outerwear",
                "brand": "Archive",
                "season": "Winter",
                "status": "storage"
            }),
        ] {
            let _ = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/items")
                        .header("content-type", "application/json")
                        .body(Body::from(body.to_string()))
                        .unwrap(),
                )
                .await
                .expect("create item response");
        }

        let filtered = app
            .oneshot(
                Request::builder()
                    .uri("/items?brand=Example&season=Summer&status=ready")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("filtered list response");

        assert_eq!(filtered.status(), StatusCode::OK);
        let body = to_json(filtered.into_body()).await;
        assert_eq!(body["items"].as_array().unwrap().len(), 1);
        assert_eq!(body["items"][0]["name"], "Summer Blazer");
    }

    #[tokio::test]
    async fn item_patch_updates_existing_record() {
        let sandbox = ApiSandbox::new();
        let app = router(sandbox.context().await);

        let created = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/items")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "name": "Wool Coat", "category": "Outerwear" }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .expect("create item response");
        let created_body = to_json(created.into_body()).await;
        let item_id = created_body["id"].as_str().unwrap();

        let patched = app
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/items/{item_id}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "brand": "Example", "status": "ready" }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .expect("patch item response");

        assert_eq!(patched.status(), StatusCode::OK);
        let patched_body = to_json(patched.into_body()).await;
        assert_eq!(patched_body["brand"], "Example");
        assert_eq!(patched_body["status"], "ready");
    }

    #[tokio::test]
    async fn item_move_and_movement_routes_work() {
        let sandbox = ApiSandbox::new();
        let app = router(sandbox.context().await);

        let created_item = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/items")
                    .header("content-type", "application/json")
                    .body(Body::from(json!({ "name": "Travel Coat" }).to_string()))
                    .unwrap(),
            )
            .await
            .expect("create item response");
        let item_body = to_json(created_item.into_body()).await;
        let item_id = item_body["id"].as_str().unwrap().to_string();

        let created_location = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/locations")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "name": "Suitcase", "location_type": "Luggage" }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .expect("create location response");
        let location_body = to_json(created_location.into_body()).await;
        let location_id = location_body["id"].as_str().unwrap().to_string();

        let moved = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/items/{item_id}/move"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "to_location_id": location_id, "reason": "packing" }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .expect("move item response");

        assert_eq!(moved.status(), StatusCode::OK);
        let moved_body = to_json(moved.into_body()).await;
        assert_eq!(moved_body["reason"], "packing");

        let movements = app
            .oneshot(
                Request::builder()
                    .uri(format!("/items/{item_id}/movements"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("list movements response");

        assert_eq!(movements.status(), StatusCode::OK);
        let movements_body = to_json(movements.into_body()).await;
        assert_eq!(movements_body["movements"][0]["reason"], "packing");
    }

    #[tokio::test]
    async fn item_patch_rejects_direct_location_change() {
        let sandbox = ApiSandbox::new();
        let app = router(sandbox.context().await);

        let created_item = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/items")
                    .header("content-type", "application/json")
                    .body(Body::from(json!({ "name": "Travel Coat" }).to_string()))
                    .unwrap(),
            )
            .await
            .expect("create item response");
        let item_body = to_json(created_item.into_body()).await;
        let item_id = item_body["id"].as_str().unwrap().to_string();

        let rejected = app
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/items/{item_id}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "current_location_id": "location-123" }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .expect("patch response");

        assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
        let body = to_json(rejected.into_body()).await;
        assert_eq!(body["error"]["code"], "USE_MOVE_ENDPOINT");
        assert_eq!(
            body["error"]["details"],
            json!({ "field": "current_location_id", "item_id": item_id })
        );
    }

    #[tokio::test]
    async fn item_media_routes_support_upload_and_list() {
        let sandbox = ApiSandbox::new();
        let app = router(sandbox.context().await);

        let created = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/items")
                    .header("content-type", "application/json")
                    .body(Body::from(json!({ "name": "Travel Coat" }).to_string()))
                    .unwrap(),
            )
            .await
            .expect("create item response");
        let created_body = to_json(created.into_body()).await;
        let item_id = created_body["id"].as_str().unwrap().to_string();

        let boundary = "mwh-boundary";
        let multipart_body = media_fixture_request(boundary, Some("Front view"));

        let upload = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/items/{item_id}/media"))
                    .header(
                        "content-type",
                        format!("multipart/form-data; boundary={boundary}"),
                    )
                    .body(Body::from(multipart_body))
                    .unwrap(),
            )
            .await
            .expect("upload media response");

        assert_eq!(upload.status(), StatusCode::CREATED);
        let upload_body = to_json(upload.into_body()).await;
        assert_eq!(upload_body["media"][0]["media_kind"], "image");

        let listed = app
            .oneshot(
                Request::builder()
                    .uri(format!("/items/{item_id}/media"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("list media response");

        assert_eq!(listed.status(), StatusCode::OK);
        let listed_body = to_json(listed.into_body()).await;
        assert_eq!(listed_body["media"][0]["caption"], "Front view");
        assert!(
            listed_body["media"][0]["relative_file_path"]
                .as_str()
                .unwrap()
                .contains(&item_id)
        );
    }

    #[tokio::test]
    async fn item_delete_and_media_delete_routes_remove_backend_state() {
        let sandbox = ApiSandbox::new();
        let app = router(sandbox.context().await);

        let created = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/items")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "name": "Delete Route Coat" }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .expect("create item response");
        let created_body = to_json(created.into_body()).await;
        let item_id = created_body["id"].as_str().unwrap().to_string();

        let boundary = "mwh-delete-boundary";
        let multipart_body = media_fixture_request(boundary, None);

        let upload = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/items/{item_id}/media"))
                    .header(
                        "content-type",
                        format!("multipart/form-data; boundary={boundary}"),
                    )
                    .body(Body::from(multipart_body))
                    .unwrap(),
            )
            .await
            .expect("upload media response");
        let upload_body = to_json(upload.into_body()).await;
        let media_id = upload_body["media"][0]["id"].as_str().unwrap().to_string();
        let relative_file_path = upload_body["media"][0]["relative_file_path"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(sandbox.data_dir.join(&relative_file_path).exists());

        let deleted_media = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/items/{item_id}/media/{media_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("delete media response");
        assert_eq!(deleted_media.status(), StatusCode::NO_CONTENT);
        assert!(!sandbox.data_dir.join(&relative_file_path).exists());

        let missing_media = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/items/{item_id}/media/{media_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("delete nonexistent media response");
        assert_eq!(missing_media.status(), StatusCode::NOT_FOUND);
        let error = to_json(missing_media.into_body()).await;
        assert_eq!(error["error"]["code"], "ITEM_MEDIA_NOT_FOUND");
        assert_eq!(
            error["error"]["details"],
            json!({"item_id":item_id, "media_id":media_id})
        );

        let deleted_item = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/items/{item_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("delete item response");
        assert_eq!(deleted_item.status(), StatusCode::NO_CONTENT);

        let missing_item = app
            .oneshot(
                Request::builder()
                    .uri(format!("/items/{item_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("get deleted item response");
        assert_eq!(missing_item.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn analysis_admission_precedes_body_reading_and_does_not_limit_imports() {
        let sandbox = ApiSandbox::new();
        let context = sandbox.context_with_missing_codex().await;
        let _first = context.service.try_begin_photo_analysis().unwrap();
        let _second = context.service.try_begin_photo_analysis().unwrap();
        let app = loopback_router(context, PairingRateLimit::default());
        let reads = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let boundary = "analysis-admission-fixture";
        let upload_request = |operator| {
            let reads = reads.clone();
            let body = Body::from_stream(futures_util::stream::once(async move {
                reads.fetch_add(1, Ordering::Relaxed);
                Ok::<_, std::convert::Infallible>(media_fixture_request(boundary, None))
            }));
            let mut request = Request::builder()
                .method("POST")
                .uri("/items/analyze-photo")
                .header(
                    "content-type",
                    format!("multipart/form-data; boundary={boundary}"),
                );
            if operator {
                request = request.extension(OperatorPrincipal);
            }
            request.body(body).unwrap()
        };
        let anonymous = app.clone().oneshot(upload_request(false)).await.unwrap();
        assert_api_error(anonymous, StatusCode::UNAUTHORIZED, "SESSION_REQUIRED").await;
        let overload = app.clone().oneshot(upload_request(true)).await.unwrap();
        assert_api_error(overload, StatusCode::TOO_MANY_REQUESTS, "ANALYSIS_BUSY").await;
        assert_eq!(reads.load(Ordering::Relaxed), 0);

        let suggestion = json!({
            "format": "MWH_ITEM_SUGGESTION_V1",
            "suggestion": {"name": "Packed shirt", "summary": "A lightweight shirt."},
        });
        let import = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/items/import-suggestion")
                    .extension(OperatorPrincipal)
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({"content": suggestion.to_string()}).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(import.status(), StatusCode::OK);
        let item = to_json(import.into_body()).await;
        assert_eq!(item["suggestion"]["name"], "Packed shirt");
    }

    fn stalled_analysis_upload() -> Request<Body> {
        use futures_util::StreamExt;

        let boundary = "analysis-deadline-fixture";
        let mut prefix = media_fixture_request(boundary, None);
        prefix.truncate(prefix.len() - format!("\r\n--{boundary}--\r\n").len());
        let body = Body::from_stream(
            futures_util::stream::once(async move { Ok::<_, std::convert::Infallible>(prefix) })
                .chain(futures_util::stream::pending()),
        );
        Request::builder()
            .method("POST")
            .uri("/items/analyze-photo")
            .header(
                "content-type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(body)
            .unwrap()
    }

    fn assert_only_analysis_recovery_lock(scratch: &Path) {
        let files = fs::read_dir(scratch)
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].file_name(), ".recovery.lock");
    }

    #[tokio::test]
    async fn stalled_analysis_upload_releases_its_permit_and_discards_stage() {
        let sandbox = ApiSandbox::new();
        let context = sandbox.context_with_missing_codex().await;
        let _held = context.service.try_begin_photo_analysis().unwrap();

        let error = analyze_item_photo_request(
            &context,
            stalled_analysis_upload(),
            Duration::from_millis(500),
        )
        .await
        .unwrap_err();
        assert!(matches!(error, AppError::Analysis(AnalysisError::Timeout)));
        assert!(context.service.try_begin_photo_analysis().is_ok());
        assert_only_analysis_recovery_lock(&context.layout.root.join("codex"));
    }

    #[tokio::test]
    async fn shutdown_cancels_stalled_analysis_upload_and_discards_stage() {
        let sandbox = ApiSandbox::new();
        let context = sandbox.context_with_missing_codex().await;
        let scratch = context.layout.root.join("codex");
        let service = context.service.clone();
        let upload = tokio::spawn(async move {
            analyze_item_photo_request(
                &context,
                stalled_analysis_upload(),
                ANALYSIS_UPLOAD_DEADLINE,
            )
            .await
        });

        tokio::time::timeout(Duration::from_secs(3), async {
            while !fs::read_dir(&scratch).is_ok_and(|mut files| {
                files.any(|file| {
                    file.is_ok_and(|entry| {
                        entry.file_name().to_string_lossy().starts_with(".upload-")
                    })
                })
            }) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("wait for a private analysis stage");
        service.cancel_analysis_for_shutdown();

        let error = tokio::time::timeout(Duration::from_secs(3), upload)
            .await
            .expect("shutdown cancels the stalled upload")
            .unwrap()
            .unwrap_err();
        assert!(matches!(
            error,
            AppError::Analysis(AnalysisError::Unavailable)
        ));
        assert_only_analysis_recovery_lock(&scratch);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn item_photo_analysis_route_returns_suggestion() {
        let sandbox = ApiSandbox::new();
        let app = router(
            sandbox
                .context_with_fake_codex(
                    r#"{
                        "name":"Camel Wool Coat",
                        "category":"Outerwear",
                        "subcategory":"Coat",
                        "brand":null,
                        "size":null,
                        "color_primary":"Camel",
                        "color_secondary":null,
                        "material":"Wool",
                        "season":"Winter",
                        "usage_contexts":["winter","formal"],
                        "formality":"Smart Casual",
                        "status":null,
                        "condition_level":"good",
                        "condition_issues":["minor creasing"],
                        "fit_notes":"Long overcoat silhouette.",
                        "alteration_notes":null,
                        "notes":"Long wool overcoat.",
                        "summary":"The image appears to show a camel wool coat.",
                        "warnings":[]
                    }"#,
                )
                .await,
        );

        let boundary = "analysis-boundary";
        let body = media_fixture_request(boundary, None);
        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/items/analyze-photo")
                    .header(
                        "content-type",
                        format!("multipart/form-data; boundary={boundary}"),
                    )
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .expect("analysis route response");

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_json(response.into_body()).await;
        assert_eq!(body["suggestion"]["name"], "Camel Wool Coat");
        assert_eq!(body["suggestion"]["category"], "Outerwear");
        assert_eq!(body["suggestion"]["usage_contexts"][0], "winter");
        assert_eq!(
            body["suggestion"]["summary"],
            "The image appears to show a camel wool coat."
        );
    }

    #[tokio::test]
    async fn item_suggestion_bootstrap_route_returns_canonical_prompt() {
        let sandbox = ApiSandbox::new();
        let app = router(sandbox.context().await);

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/items/suggestion-bootstrap")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("bootstrap route response");

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_json(response.into_body()).await;
        assert_eq!(body["format"], "MWH_ITEM_SUGGESTION_V1");
        assert!(
            body["prompt"]
                .as_str()
                .unwrap()
                .contains("reply with JSON only")
        );
    }

    #[tokio::test]
    async fn import_item_suggestion_route_returns_normalized_suggestion() {
        let sandbox = ApiSandbox::new();
        let app = router(sandbox.context().await);

        let response = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/items/import-suggestion")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "content": "```json\n{\n  \"format\": \"MWH_ITEM_SUGGESTION_V1\",\n  \"suggestion\": {\n    \"name\": \"  Linen Shirt  \",\n    \"category\": \" Tops \",\n    \"subcategory\": null,\n    \"brand\": null,\n    \"size\": null,\n    \"color_primary\": \" White \",\n    \"color_secondary\": null,\n    \"material\": \" Linen \",\n    \"season\": \" Summer \",\n    \"usage_contexts\": [\" Summer \", \" resort \"],\n    \"formality\": null,\n    \"status\": null,\n    \"condition_level\": \" good \",\n    \"condition_issues\": [],\n    \"fit_notes\": \" Relaxed warm-weather fit. \",\n    \"alteration_notes\": null,\n    \"notes\": \" Breathable layer. \",\n    \"summary\": \"  The image appears to show a white linen shirt. \",\n    \"warnings\": [\" Collar is partly folded. \"]\n  }\n}\n```"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .expect("import suggestion response");

        assert_eq!(response.status(), StatusCode::OK);
        let body = to_json(response.into_body()).await;
        assert_eq!(body["suggestion"]["name"], "Linen Shirt");
        assert_eq!(body["suggestion"]["category"], "Tops");
        assert_eq!(body["suggestion"]["color_primary"], "White");
        assert_eq!(body["suggestion"]["usage_contexts"][0], "Summer");
        assert_eq!(
            body["suggestion"]["summary"],
            "The image appears to show a white linen shirt."
        );
    }

    #[tokio::test]
    async fn location_routes_support_create_list_and_get() {
        let sandbox = ApiSandbox::new();
        let app = router(sandbox.context().await);

        let create_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/locations")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "name": "Hall Closet",
                            "location_type": "Closet"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .expect("create location response");

        assert_eq!(create_response.status(), StatusCode::CREATED);
        let created_location = to_json(create_response.into_body()).await;
        let location_id = created_location["id"].as_str().unwrap().to_string();

        let list_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/locations")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("list locations response");
        assert_eq!(list_response.status(), StatusCode::OK);
        let list_body = to_json(list_response.into_body()).await;
        assert_eq!(list_body["locations"][0]["name"], "Hall Closet");

        let get_response = app
            .oneshot(
                Request::builder()
                    .uri(format!("/locations/{location_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("get location response");
        assert_eq!(get_response.status(), StatusCode::OK);
        let get_body = to_json(get_response.into_body()).await;
        assert_eq!(get_body["id"], location_id);
    }

    #[tokio::test]
    async fn trip_routes_support_create_get_patch_and_trip_items() {
        let sandbox = ApiSandbox::new();
        let app = router(sandbox.context().await);

        let created_item = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/items")
                    .header("content-type", "application/json")
                    .body(Body::from(json!({ "name": "Merino Tee" }).to_string()))
                    .unwrap(),
            )
            .await
            .expect("create item response");
        let item_body = to_json(created_item.into_body()).await;
        let item_id = item_body["id"].as_str().unwrap().to_string();

        let created_trip = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/trips")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "name": "Rome Weekend", "destination": "Rome" }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .expect("create trip response");
        assert_eq!(created_trip.status(), StatusCode::CREATED);
        let trip_body = to_json(created_trip.into_body()).await;
        let trip_id = trip_body["id"].as_str().unwrap().to_string();

        let patched_trip = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/trips/{trip_id}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "luggage_type": "carry-on", "notes": "Two nights" }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .expect("patch trip response");
        assert_eq!(patched_trip.status(), StatusCode::OK);
        let patched_trip_body = to_json(patched_trip.into_body()).await;
        assert_eq!(patched_trip_body["luggage_type"], "carry-on");

        let added_trip_item = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/trips/{trip_id}/items"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "item_id": item_id,
                            "planned_day": "day-1",
                            "status": "planned"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .expect("add trip item response");
        assert_eq!(added_trip_item.status(), StatusCode::CREATED);
        let trip_item_body = to_json(added_trip_item.into_body()).await;
        let trip_item_id = trip_item_body["id"].as_str().unwrap().to_string();

        let updated_trip_item = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/trips/{trip_id}/items/{trip_item_id}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "status": "packed", "notes": "Packed in top section" }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .expect("patch trip item response");
        assert_eq!(updated_trip_item.status(), StatusCode::OK);
        let updated_trip_item_body = to_json(updated_trip_item.into_body()).await;
        assert_eq!(updated_trip_item_body["status"], "packed");

        let trip_items = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/trips/{trip_id}/items"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("list trip items response");
        assert_eq!(trip_items.status(), StatusCode::OK);
        let trip_items_body = to_json(trip_items.into_body()).await;
        assert_eq!(
            trip_items_body["trip_items"][0]["notes"],
            "Packed in top section"
        );

        let deleted = app
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/trips/{trip_id}/items/{trip_item_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("delete trip item response");
        assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    }

    #[tokio::test]
    async fn physical_tag_routes_support_create_get_list_and_resolve() {
        let sandbox = ApiSandbox::new();
        let app = router(sandbox.context().await);

        let created_item = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/items")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({ "name": "Corduroy Overshirt" }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .expect("create item response");
        let item_body = to_json(created_item.into_body()).await;
        let item_id = item_body["id"].as_str().unwrap().to_string();

        let created_tag = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/tags")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "tag_type": "nfc",
                            "external_identifier": "04-A2-88-FF",
                            "label": "Overshirt NFC",
                            "bound_entity_type": "item",
                            "bound_entity_id": item_id
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .expect("create tag response");
        assert_eq!(created_tag.status(), StatusCode::CREATED);
        let tag_body = to_json(created_tag.into_body()).await;
        let tag_id = tag_body["id"].as_str().unwrap().to_string();

        let listed_tags = app
            .clone()
            .oneshot(Request::builder().uri("/tags").body(Body::empty()).unwrap())
            .await
            .expect("list tags response");
        assert_eq!(listed_tags.status(), StatusCode::OK);
        let listed_tags_body = to_json(listed_tags.into_body()).await;
        assert_eq!(
            listed_tags_body["tags"][0]["external_identifier"],
            "04-A2-88-FF"
        );

        let fetched_tag = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/tags/{tag_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("get tag response");
        assert_eq!(fetched_tag.status(), StatusCode::OK);

        let resolved_tag = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/tags/resolve")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "tag_type": "nfc",
                            "external_identifier": "04-A2-88-FF"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .expect("resolve tag response");
        assert_eq!(resolved_tag.status(), StatusCode::OK);
        let resolved_body = to_json(resolved_tag.into_body()).await;
        assert_eq!(resolved_body["entity_name"], "Corduroy Overshirt");
    }

    #[tokio::test]
    async fn physical_tag_routes_support_update_and_delete() {
        let sandbox = ApiSandbox::new();
        let app = router(sandbox.context().await);

        let created_location = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/locations")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "name": "Travel Shelf",
                            "location_type": "Shelf"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .expect("create location response");
        let location_body = to_json(created_location.into_body()).await;
        let location_id = location_body["id"].as_str().unwrap().to_string();

        let created_item = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/items")
                    .header("content-type", "application/json")
                    .body(Body::from(json!({ "name": "Travel Coat" }).to_string()))
                    .unwrap(),
            )
            .await
            .expect("create item response");
        let item_body = to_json(created_item.into_body()).await;
        let item_id = item_body["id"].as_str().unwrap().to_string();

        let created_tag = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/tags")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "tag_type": "nfc",
                            "external_identifier": "update-tag-001",
                            "label": "Shelf NFC",
                            "bound_entity_type": "location",
                            "bound_entity_id": location_id
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .expect("create tag response");
        let tag_body = to_json(created_tag.into_body()).await;
        let tag_id = tag_body["id"].as_str().unwrap().to_string();

        let updated_tag = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/tags/{tag_id}"))
                    .header("content-type", "application/json")
                    .body(Body::from(
                        json!({
                            "label": "Travel Coat NFC",
                            "bound_entity_type": "item",
                            "bound_entity_id": item_id,
                            "notes": "Moved to garment tag"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .expect("update tag response");
        assert_eq!(updated_tag.status(), StatusCode::OK);
        let updated_body = to_json(updated_tag.into_body()).await;
        assert_eq!(updated_body["label"], "Travel Coat NFC");
        assert_eq!(updated_body["bound_entity_type"], "item");
        assert_eq!(updated_body["notes"], "Moved to garment tag");

        let deleted = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/tags/{tag_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("delete tag response");
        assert_eq!(deleted.status(), StatusCode::NO_CONTENT);

        let fetched_after_delete = app
            .oneshot(
                Request::builder()
                    .uri(format!("/tags/{tag_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("get deleted tag response");
        assert_eq!(fetched_after_delete.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn classified_api_routes_require_the_right_principal() {
        let sandbox = ApiSandbox::new();
        let context = sandbox.context().await;
        let pairing = PairingRateLimit::default();
        let local = loopback_router(context.clone(), pairing.clone());
        let device = device_router(context.clone(), pairing);
        let bundle = enroll_fixture_device(&context).await;
        let lease = open_fixture_session(&device, &bundle, "/device-sessions", "https").await;
        let authorization = format!("Bearer {}", lease.session_token);

        for (path, status, code) in [
            ("/server-info", StatusCode::UNAUTHORIZED, "SESSION_REQUIRED"),
            ("/items", StatusCode::UNAUTHORIZED, "SESSION_REQUIRED"),
            (
                "/pairing-approvals",
                StatusCode::UNAUTHORIZED,
                "SESSION_REQUIRED",
            ),
            (
                "/trusted-devices",
                StatusCode::UNAUTHORIZED,
                "SESSION_REQUIRED",
            ),
            (
                "/device-sessions",
                StatusCode::UNAUTHORIZED,
                "SESSION_REQUIRED",
            ),
            ("/unclassified", StatusCode::NOT_FOUND, "ROUTE_NOT_FOUND"),
        ] {
            let response = local
                .clone()
                .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_api_error(response, status, code).await;
        }
        let response = local
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/pairing-approvals")
                    .header(header::AUTHORIZATION, &authorization)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_api_error(response, StatusCode::FORBIDDEN, "FORBIDDEN").await;
        let response = local
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/items")
                    .extension(OperatorPrincipal)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_api_error(response, StatusCode::FORBIDDEN, "FORBIDDEN").await;

        for (app, path) in [
            (local.clone(), "/items/suggestion-bootstrap"),
            (local, "/trusted-devices"),
        ] {
            let response = app
                .oneshot(
                    Request::builder()
                        .uri(path)
                        .extension(OperatorPrincipal)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
        }
        let response = device
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/server-info")
                    .header(header::AUTHORIZATION, &authorization)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        let response = device
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/trusted-devices")
                    .extension(OperatorPrincipal)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_api_error(response, StatusCode::NOT_FOUND, "ROUTE_NOT_FOUND").await;
        let response = device
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        for (path, code) in [
            ("/device-sessions/synthetic/heartbeat", "SESSION_REQUIRED"),
            ("/device-sessions/synthetic/close", "SESSION_REQUIRED"),
        ] {
            let response = device
                .clone()
                .oneshot(
                    Request::builder()
                        .method("POST")
                        .uri(path)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_api_error(response, StatusCode::UNAUTHORIZED, code).await;
        }
    }

    #[tokio::test]
    async fn pairing_approval_can_be_read_once_and_consumed_once_under_concurrency() {
        let sandbox = ApiSandbox::new();
        let context = sandbox.context().await;
        let pairing = PairingRateLimit::default();
        let local = loopback_router(context.clone(), pairing.clone());
        let device = device_router(context.clone(), pairing);
        let approval = local
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/pairing-approvals")
                    .extension(OperatorPrincipal)
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"requested_device_name":"Synthetic device"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(approval.status(), StatusCode::CREATED);
        assert_eq!(approval.headers()["cache-control"], "no-store");
        let body = to_json(approval.into_body()).await;
        let code = body["pairing_code"].as_str().unwrap();
        assert_eq!(code.len(), 12);
        let approval_id = body["id"].as_str().unwrap();

        let listed = local
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/pairing-approvals")
                    .extension(OperatorPrincipal)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let approvals = to_json(listed.into_body()).await;
        assert_eq!(approvals["approvals"][0]["id"], approval_id);
        assert!(approvals["approvals"][0].get("pairing_code").is_none());
        assert!(!approvals.to_string().contains(code));

        let mut requests = tokio::task::JoinSet::new();
        for host in 1..=16 {
            let app = device.clone();
            let request = pairing_request(code, ([192, 0, 2, host], 12345).into());
            requests.spawn(async move { app.oneshot(request).await.unwrap() });
        }
        let mut enrolled = 0;
        while let Some(response) = requests.join_next().await {
            let response = response.unwrap();
            if response.status() == StatusCode::CREATED {
                enrolled += 1;
                assert_eq!(response.headers()["cache-control"], "no-store");
                let bundle = to_json(response.into_body()).await;
                assert_eq!(bundle["device"]["display_name"], "Synthetic device");
            } else {
                assert_api_error(response, StatusCode::UNAUTHORIZED, "PAIRING_INVALID").await;
            }
        }
        assert_eq!(enrolled, 1);
        assert_eq!(
            context.service.list_trusted_devices().await.unwrap().len(),
            1
        );
        let response = local
            .oneshot(pairing_request(code, ([127, 0, 0, 1], 12345).into()))
            .await
            .unwrap();
        assert_api_error(response, StatusCode::UNAUTHORIZED, "PAIRING_INVALID").await;
    }

    #[tokio::test]
    async fn pairing_rejects_expired_approvals_and_limits_failures_per_peer() {
        let sandbox = ApiSandbox::new();
        let context = sandbox.context().await;
        let approval = context
            .service
            .create_pairing_approval(NewPairingApproval {
                requested_device_name: None,
            })
            .await
            .unwrap();
        let mut conn = crate::db::open_connection(&context.layout.database_file)
            .await
            .unwrap();
        sqlx::query("UPDATE pairing_approvals SET expires_at = '2000-01-01 00:00:00' WHERE id = ?")
            .bind(approval.id)
            .execute(&mut conn)
            .await
            .unwrap();
        let app = device_router(context.clone(), PairingRateLimit::default());
        let peer = ([192, 0, 2, 1], 12345).into();
        for _ in 0..5 {
            let response = app
                .clone()
                .oneshot(pairing_request(&approval.pairing_code, peer))
                .await
                .unwrap();
            assert_api_error(response, StatusCode::UNAUTHORIZED, "PAIRING_INVALID").await;
        }
        let response = app
            .clone()
            .oneshot(pairing_request(&approval.pairing_code, peer))
            .await
            .unwrap();
        let delay: u64 = response.headers()["retry-after"]
            .to_str()
            .unwrap()
            .parse()
            .unwrap();
        assert!((1..=600).contains(&delay));
        assert_api_error(response, StatusCode::TOO_MANY_REQUESTS, "RATE_LIMITED").await;
        let valid = context
            .service
            .create_pairing_approval(NewPairingApproval {
                requested_device_name: None,
            })
            .await
            .unwrap();
        let mut request = pairing_request(&valid.pairing_code, ([192, 0, 2, 2], 12345).into());
        request.extensions_mut().remove::<ConnectInfo<SocketAddr>>();
        request
            .headers_mut()
            .insert("x-forwarded-for", HeaderValue::from_static("127.0.0.1"));
        let response = app.clone().oneshot(request).await.unwrap();
        assert_api_error(response, StatusCode::FORBIDDEN, "FORBIDDEN").await;
        let response = app
            .oneshot(pairing_request(
                &valid.pairing_code,
                ([192, 0, 2, 2], 12345).into(),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
    }

    #[tokio::test]
    async fn device_session_protocol_enforces_proof_lease_ownership_and_revocation() {
        let sandbox = ApiSandbox::new();
        let context = sandbox.context().await;
        let pairing = PairingRateLimit::default();
        let app = loopback_router(context.clone(), pairing.clone());
        let external = crate::web::external_device_router(context.clone(), pairing);
        let device = enroll_fixture_device(&context).await;
        let path = "/device-sessions";
        let peer = ([127, 0, 0, 1], 12345).into();

        let legacy = json!({
            "device_id": device.device.id,
            "certificate_pem": device.certificate_pem,
            "transport_kind": "http",
        });
        let response = app
            .clone()
            .oneshot(device_session_request(
                "POST",
                "/device-sessions/open",
                peer,
                Some(legacy),
                None,
            ))
            .await
            .unwrap();
        assert_api_error(response, StatusCode::UNAUTHORIZED, "REPAIR_REQUIRED").await;

        let challenge = issue_fixture_challenge(&app, &device, path).await;
        let proof = fixture_session_proof(&device, &challenge, "http");
        let mut wrong_listener = proof.clone();
        wrong_listener["transport_kind"] = json!("https");
        let response = app
            .clone()
            .oneshot(device_session_request(
                "POST",
                "/device-sessions/open",
                peer,
                Some(wrong_listener),
                None,
            ))
            .await
            .unwrap();
        assert_api_error(response, StatusCode::BAD_REQUEST, "INVALID_REQUEST").await;

        let response = app
            .clone()
            .oneshot(device_session_request(
                "POST",
                "/device-sessions/open",
                peer,
                Some(proof.clone()),
                None,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        let lease: DeviceSessionLease =
            serde_json::from_value(to_json(response.into_body()).await).unwrap();
        let retry = app
            .clone()
            .oneshot(device_session_request(
                "POST",
                "/device-sessions/open",
                peer,
                Some(proof),
                None,
            ))
            .await
            .unwrap();
        assert_api_error(retry, StatusCode::UNAUTHORIZED, "SESSION_PROOF_INVALID").await;

        let wrong_lease = app
            .clone()
            .oneshot(device_session_request(
                "POST",
                "/device-sessions/another-fixture/close",
                peer,
                Some(json!({"reason":"done"})),
                Some(&lease.session_token),
            ))
            .await
            .unwrap();
        assert_api_error(wrong_lease, StatusCode::FORBIDDEN, "FORBIDDEN").await;

        let heartbeat_path = format!("/device-sessions/{}/heartbeat", lease.session.id);
        let invalid_body = app
            .clone()
            .oneshot(device_session_request(
                "POST",
                &heartbeat_path,
                peer,
                Some(json!({"session_token":"fixture-body-field"})),
                Some(&lease.session_token),
            ))
            .await
            .unwrap();
        assert_api_error(invalid_body, StatusCode::BAD_REQUEST, "INVALID_REQUEST").await;
        let heartbeat = app
            .clone()
            .oneshot(device_session_request(
                "POST",
                &heartbeat_path,
                peer,
                Some(json!({})),
                Some(&lease.session_token),
            ))
            .await
            .unwrap();
        assert_eq!(heartbeat.status(), StatusCode::OK);
        let session: DeviceSession =
            serde_json::from_value(to_json(heartbeat.into_body()).await).unwrap();
        assert_eq!(session.id, lease.session.id);
        assert_eq!(session.status, "active");

        let close_path = format!("/device-sessions/{}/close", lease.session.id);
        let unknown_bearer = (if lease.session_token.starts_with('0') {
            "1"
        } else {
            "0"
        })
        .repeat(64);
        let unknown = app
            .clone()
            .oneshot(device_session_request(
                "POST",
                &close_path,
                peer,
                Some(json!({"reason":"unknown credential"})),
                Some(&unknown_bearer),
            ))
            .await
            .unwrap();
        assert_api_error(unknown, StatusCode::UNAUTHORIZED, "SESSION_REQUIRED").await;

        let closed = app
            .clone()
            .oneshot(device_session_request(
                "POST",
                &close_path,
                peer,
                Some(json!({"reason":"completed"})),
                Some(&lease.session_token),
            ))
            .await
            .unwrap();
        assert_eq!(closed.status(), StatusCode::NO_CONTENT);
        let repeated = app
            .clone()
            .oneshot(device_session_request(
                "POST",
                &close_path,
                peer,
                Some(json!({"reason":"overwriting the first close"})),
                Some(&lease.session_token),
            ))
            .await
            .unwrap();
        assert_api_error(repeated, StatusCode::UNAUTHORIZED, "SESSION_CLOSED").await;
        let stored = context
            .service
            .list_device_sessions()
            .await
            .unwrap()
            .into_iter()
            .find(|session| session.id == lease.session.id)
            .unwrap();
        assert_eq!(stored.status, "closed");
        assert_eq!(stored.end_reason.as_deref(), Some("completed"));

        let response = app
            .clone()
            .oneshot(device_session_request(
                "GET",
                "/items",
                peer,
                None,
                Some(&lease.session_token),
            ))
            .await
            .unwrap();
        assert_api_error(response, StatusCode::UNAUTHORIZED, "SESSION_CLOSED").await;

        let lease =
            open_fixture_session(&external, &device, "/api/v1/device-sessions", "https").await;

        let created = external
            .clone()
            .oneshot(device_session_request(
                "POST",
                "/api/v1/items",
                peer,
                Some(json!({"name":"Synthetic media fixture"})),
                Some(&lease.session_token),
            ))
            .await
            .unwrap();
        assert_eq!(created.status(), StatusCode::CREATED);
        let created = to_json(created.into_body()).await;
        let item_id = created["id"].as_str().unwrap();
        let media_item = context
            .service
            .attach_item_media(
                item_id,
                crate::domain::NewItemMediaInput {
                    media_kind: String::new(),
                    original_filename: Some("auth-002-fixture.png".into()),
                    mime_type: "image/png".into(),
                    caption: None,
                    bytes: TEST_PNG.to_vec(),
                },
            )
            .await
            .unwrap();
        let media_path = format!("/{}", media_item.relative_file_path);
        let missing_credentials = external
            .clone()
            .oneshot(device_session_request("GET", &media_path, peer, None, None))
            .await
            .unwrap();
        assert_api_error(
            missing_credentials,
            StatusCode::UNAUTHORIZED,
            "SESSION_REQUIRED",
        )
        .await;
        let media = external
            .clone()
            .oneshot(device_session_request(
                "GET",
                &media_path,
                peer,
                None,
                Some(&lease.session_token),
            ))
            .await
            .unwrap();
        assert_eq!(media.status(), StatusCode::OK);
        assert_eq!(media.headers()[header::CACHE_CONTROL], "private, no-store");
        assert!(to_bytes(media.into_body(), 512).await.unwrap().as_ref() == TEST_PNG);

        let device_path = format!("/trusted-devices/{}", device.device.id);
        let revoke = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(device_path)
                    .extension(OperatorPrincipal)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(revoke.status(), StatusCode::NO_CONTENT);
        let rejected = external
            .oneshot(device_session_request(
                "GET",
                &media_path,
                peer,
                None,
                Some(&lease.session_token),
            ))
            .await
            .unwrap();
        assert_api_error(rejected, StatusCode::UNAUTHORIZED, "DEVICE_REVOKED").await;
    }

    #[tokio::test]
    async fn expired_lease_is_rejected_by_route_guard() {
        let sandbox = ApiSandbox::new();
        let context = sandbox.context().await;
        let app = loopback_router(context.clone(), PairingRateLimit::default());
        let device = enroll_fixture_device(&context).await;
        let lease = open_fixture_session(&app, &device, "/device-sessions", "http").await;
        let mut connection = crate::db::open_connection(&context.layout.database_file)
            .await
            .unwrap();
        sqlx::query("UPDATE device_sessions SET expires_at = '2000-01-01 00:00:00' WHERE id = ?")
            .bind(lease.session.id)
            .execute(&mut connection)
            .await
            .unwrap();
        let request = device_session_request(
            "GET",
            "/server-info",
            ([127, 0, 0, 1], 12345).into(),
            None,
            Some(&lease.session_token),
        );
        let response = app.oneshot(request).await.unwrap();
        assert_api_error(response, StatusCode::UNAUTHORIZED, "SESSION_EXPIRED").await;
    }

    #[tokio::test]
    async fn challenge_issuance_budget_is_shared_across_listeners() {
        let sandbox = ApiSandbox::new();
        let context = sandbox.context().await;
        let device = enroll_fixture_device(&context).await;
        let pairing = PairingRateLimit::default();
        let local = loopback_router(context.clone(), pairing.clone());
        let external = device_router(context, pairing);
        for app in [&local, &external, &local, &external, &local] {
            issue_fixture_challenge(app, &device, "/device-sessions").await;
        }
        let response = external
            .oneshot(device_session_request(
                "POST",
                "/device-sessions/challenge",
                ([127, 0, 0, 1], 12345).into(),
                Some(json!({"device_id":device.device.id})),
                None,
            ))
            .await
            .unwrap();
        assert!(response.headers().contains_key(header::RETRY_AFTER));
        assert_api_error(response, StatusCode::TOO_MANY_REQUESTS, "RATE_LIMITED").await;
    }

    async fn enroll_fixture_device(context: &AppContext) -> TrustedDeviceBundle {
        let approval = context
            .service
            .create_pairing_approval(NewPairingApproval {
                requested_device_name: None,
            })
            .await
            .unwrap();
        context
            .service
            .complete_pairing(CompletePairingInput {
                pairing_code: approval.pairing_code,
                display_name: "Synthetic proof fixture".into(),
            })
            .await
            .unwrap()
    }

    async fn issue_fixture_challenge(
        app: &Router,
        device: &TrustedDeviceBundle,
        path: &str,
    ) -> String {
        let response = app
            .clone()
            .oneshot(device_session_request(
                "POST",
                &format!("{path}/challenge"),
                ([127, 0, 0, 1], 12345).into(),
                Some(json!({"device_id": device.device.id})),
                None,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        let challenge: SessionChallengeResponse =
            serde_json::from_value(to_json(response.into_body()).await).unwrap();
        assert_eq!(challenge.expires_in_seconds, 60);
        assert_eq!(challenge.challenge.len(), 64);
        challenge.challenge
    }

    async fn open_fixture_session(
        app: &Router,
        device: &TrustedDeviceBundle,
        path: &str,
        transport_kind: &str,
    ) -> DeviceSessionLease {
        let challenge = issue_fixture_challenge(app, device, path).await;
        let response = app
            .clone()
            .oneshot(device_session_request(
                "POST",
                &format!("{path}/open"),
                ([127, 0, 0, 1], 12345).into(),
                Some(fixture_session_proof(device, &challenge, transport_kind)),
                None,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        serde_json::from_value(to_json(response.into_body()).await).unwrap()
    }

    fn fixture_session_proof(
        device: &TrustedDeviceBundle,
        challenge: &str,
        transport_kind: &str,
    ) -> Value {
        use ring::rand::SystemRandom;
        use ring::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair};
        use std::fmt::Write as _;

        let (_, pem) = x509_parser::pem::parse_x509_pem(device.private_key_pem.as_bytes()).unwrap();
        let rng = SystemRandom::new();
        let key =
            EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &pem.contents, &rng).unwrap();
        let payload = format!(
            "MyWardrobeHelper/v1/session\n{}\n{challenge}",
            device.device.id
        );
        let proof = key.sign(&rng, payload.as_bytes()).unwrap();
        let mut proof_hex = String::new();
        for byte in proof.as_ref() {
            write!(proof_hex, "{byte:02x}").unwrap();
        }
        json!({
            "device_id": device.device.id, "challenge": challenge,
            "signature_der_hex": proof_hex, "transport_kind": transport_kind,
        })
    }

    fn device_session_request(
        method: &str,
        path: &str,
        peer: SocketAddr,
        value: Option<Value>,
        bearer: Option<&str>,
    ) -> Request<Body> {
        let mut request = Request::builder()
            .method(method)
            .uri(path)
            .extension(ConnectInfo(peer));
        if let Some(bearer) = bearer {
            request = request.header(header::AUTHORIZATION, format!("Bearer {bearer}"));
        }
        if let Some(value) = value {
            return request
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(value.to_string()))
                .unwrap();
        }
        request.body(Body::empty()).unwrap()
    }

    fn pairing_request(code: &str, peer: SocketAddr) -> Request<Body> {
        Request::builder()
            .method("POST")
            .uri("/pairing/complete")
            .extension(ConnectInfo(peer))
            .header("content-type", "application/json")
            .body(Body::from(
                json!({"pairing_code": code, "display_name": "Synthetic device"}).to_string(),
            ))
            .unwrap()
    }

    async fn assert_api_error(response: Response, status: StatusCode, code: &str) {
        assert_eq!(response.status(), status);
        let request_id = response.headers()["x-request-id"]
            .to_str()
            .unwrap()
            .to_owned();
        let body = to_json(response.into_body()).await;
        assert_eq!(body["error"]["code"], code);
        assert_eq!(body["error"]["request_id"], request_id);
    }

    #[tokio::test]
    async fn internal_error_keeps_diagnostic_cause_out_of_the_response() {
        let response = ApiError::from(AppError::io(
            "write /synthetic-private-dir/fixture.log",
            std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "synthetic private data",
            ),
        ))
        .into_response();

        let context = response.extensions().get::<ResponseLogContext>().unwrap();
        assert_eq!(context.error_code, "INTERNAL_ERROR");
        assert_eq!(
            context.sanitized_cause.as_deref(),
            Some("io.PermissionDenied")
        );
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let request_id = response.headers()["x-request-id"]
            .to_str()
            .unwrap()
            .to_owned();
        assert_eq!(
            to_json(response.into_body()).await,
            json!({"error":{
                "code": "INTERNAL_ERROR",
                "message": "Internal server error",
                "request_id": request_id,
            }})
        );
    }

    #[tokio::test]
    async fn missing_item_uses_structured_error_shape() {
        let sandbox = ApiSandbox::new();
        let app = router(sandbox.context().await);

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/items/does-not-exist")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .expect("missing item response");

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let body = to_json(response.into_body()).await;
        assert_eq!(body["error"]["code"], "ITEM_NOT_FOUND");
        assert_eq!(body["error"]["message"], "Item not found");
        assert_eq!(body["error"]["details"]["item_id"], "does-not-exist");
    }

    async fn to_json(body: Body) -> Value {
        let bytes = to_bytes(body, usize::MAX).await.expect("read body");
        serde_json::from_slice(&bytes).expect("valid json")
    }

    struct ApiSandbox {
        root: PathBuf,
        data_dir: PathBuf,
    }

    impl ApiSandbox {
        fn new() -> Self {
            static COUNTER: AtomicU64 = AtomicU64::new(0);

            let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
            let root = env::temp_dir().join(format!(
                "mywardrobehelper-api-test-{}-{}",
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

        async fn context_with_command(&self, command_path: PathBuf) -> AppContext {
            let config = AppConfig {
                host: DEFAULT_HOST.to_string(),
                port: DEFAULT_PORT,
                data_dir: self.data_dir.clone(),
                log_level: crate::infra::LogLevel::Info,
            };
            init_app(&config).await.expect("initialize database");
            Self::initialized_context(config, command_path)
        }

        async fn context_with_missing_codex(&self) -> AppContext {
            self.context_with_command(self.root.join("missing-codex-command"))
                .await
        }

        fn initialized_context(config: AppConfig, command_path: PathBuf) -> AppContext {
            let layout = AppLayout::from_data_dir(config.data_dir.clone());
            let repository = SqliteWardrobeRepository::new(layout.database_file.clone());
            let service = WardrobeService::new(
                repository,
                MediaStorage::new(layout.root.clone()),
                CodexItemAnalyzer::with_command(layout.root.join("codex"), command_path),
                TrustedDeviceAuthority::new(&layout.root),
            );
            AppContext {
                config,
                layout,
                service,
            }
        }

        #[cfg(unix)]
        async fn context_with_fake_codex(&self, payload: &str) -> AppContext {
            let config = AppConfig {
                host: DEFAULT_HOST.to_string(),
                port: DEFAULT_PORT,
                data_dir: self.data_dir.clone(),
                log_level: crate::infra::LogLevel::Info,
            };

            init_app(&config).await.expect("initialize database");
            let script_path = write_fake_codex_script(&self.root, payload);
            Self::initialized_context(config, script_path)
        }
    }

    #[cfg(unix)]
    fn write_fake_codex_script(root: &Path, payload: &str) -> PathBuf {
        let script_path = root.join("fake-codex.sh");
        let script = format!(
            "#!/bin/sh\noutput=\"\"\nwhile [ \"$#\" -gt 0 ]; do\n  if [ \"$1\" = \"--help\" ]; then exit 0; fi\n  if [ \"$1\" = \"--output-last-message\" ]; then\n    output=\"$2\"\n    shift 2\n    continue\n  fi\n  shift\n done\nprintf '%s' '{}' > \"$output\"\n",
            payload.replace('\'', "'\"'\"'")
        );
        fs::write(&script_path, script).expect("write fake codex script");
        let mut permissions = fs::metadata(&script_path)
            .expect("script metadata")
            .permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&script_path, permissions).expect("chmod fake codex script");
        script_path
    }

    impl Drop for ApiSandbox {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }
}
