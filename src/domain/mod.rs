pub mod patch;

use serde::{Deserialize, Serialize};

pub const EXTERNAL_ITEM_SUGGESTION_FORMAT: &str = "MWH_ITEM_SUGGESTION_V1";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub category: Option<String>,
    pub subcategory: Option<String>,
    pub brand: Option<String>,
    pub size: Option<String>,
    pub color_primary: Option<String>,
    pub color_secondary: Option<String>,
    pub material: Option<String>,
    pub season: Option<String>,
    pub usage_contexts: Vec<String>,
    pub formality: Option<String>,
    pub status: Option<String>,
    pub lifecycle_state: Option<String>,
    pub current_location_id: Option<String>,
    pub remembered_last_used: Option<String>,
    pub recorded_use_dates: Vec<String>,
    pub last_used_on: Option<String>,
    pub wear_count: i64,
    pub production_date: Option<String>,
    pub acquired_on: Option<String>,
    pub purchase_price: Option<f64>,
    pub cost_per_wear: Option<f64>,
    pub acquisition_source: Option<String>,
    pub provenance_type: Option<String>,
    pub care_instructions: Option<String>,
    pub last_cleaned_on: Option<String>,
    pub last_repaired_on: Option<String>,
    pub needs_repair: bool,
    pub condition_level: Option<String>,
    pub condition_issues: Vec<String>,
    pub fit_notes: Option<String>,
    pub alteration_notes: Option<String>,
    pub notes: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewItem {
    pub name: String,
    pub category: Option<String>,
    pub subcategory: Option<String>,
    pub brand: Option<String>,
    pub size: Option<String>,
    pub color_primary: Option<String>,
    pub color_secondary: Option<String>,
    pub material: Option<String>,
    pub season: Option<String>,
    pub usage_contexts: Vec<String>,
    pub formality: Option<String>,
    pub status: Option<String>,
    pub lifecycle_state: Option<String>,
    pub current_location_id: Option<String>,
    pub remembered_last_used: Option<String>,
    pub recorded_use_dates: Vec<String>,
    pub production_date: Option<String>,
    pub acquired_on: Option<String>,
    pub purchase_price: Option<f64>,
    pub acquisition_source: Option<String>,
    pub provenance_type: Option<String>,
    pub care_instructions: Option<String>,
    pub last_cleaned_on: Option<String>,
    pub last_repaired_on: Option<String>,
    pub needs_repair: bool,
    pub condition_level: Option<String>,
    pub condition_issues: Vec<String>,
    pub fit_notes: Option<String>,
    pub alteration_notes: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpdateItemInput {
    pub name: String,
    pub category: Option<String>,
    pub subcategory: Option<String>,
    pub brand: Option<String>,
    pub size: Option<String>,
    pub color_primary: Option<String>,
    pub color_secondary: Option<String>,
    pub material: Option<String>,
    pub season: Option<String>,
    pub usage_contexts: Vec<String>,
    pub formality: Option<String>,
    pub status: Option<String>,
    pub lifecycle_state: Option<String>,
    pub current_location_id: Option<String>,
    pub remembered_last_used: Option<String>,
    pub recorded_use_dates: Vec<String>,
    pub production_date: Option<String>,
    pub acquired_on: Option<String>,
    pub purchase_price: Option<f64>,
    pub acquisition_source: Option<String>,
    pub provenance_type: Option<String>,
    pub care_instructions: Option<String>,
    pub last_cleaned_on: Option<String>,
    pub last_repaired_on: Option<String>,
    pub needs_repair: bool,
    pub condition_level: Option<String>,
    pub condition_issues: Vec<String>,
    pub fit_notes: Option<String>,
    pub alteration_notes: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemMedia {
    pub id: String,
    pub item_id: String,
    pub media_kind: String,
    pub relative_file_path: String,
    pub original_filename: String,
    pub mime_type: String,
    pub file_size_bytes: i64,
    pub duration_ms: Option<i64>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub caption: Option<String>,
    pub sort_order: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewItemMediaInput {
    pub media_kind: String,
    pub original_filename: Option<String>,
    pub mime_type: String,
    pub caption: Option<String>,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnalyzeItemPhotoInput {
    pub original_filename: Option<String>,
    pub mime_type: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemPhotoAnalysisSuggestion {
    pub name: Option<String>,
    pub category: Option<String>,
    pub subcategory: Option<String>,
    pub brand: Option<String>,
    pub size: Option<String>,
    pub color_primary: Option<String>,
    pub color_secondary: Option<String>,
    pub material: Option<String>,
    pub season: Option<String>,
    #[serde(default)]
    pub usage_contexts: Vec<String>,
    pub formality: Option<String>,
    pub status: Option<String>,
    pub lifecycle_state: Option<String>,
    pub remembered_last_used: Option<String>,
    #[serde(default)]
    pub recorded_use_dates: Vec<String>,
    pub production_date: Option<String>,
    pub acquired_on: Option<String>,
    pub purchase_price: Option<f64>,
    pub acquisition_source: Option<String>,
    pub provenance_type: Option<String>,
    pub care_instructions: Option<String>,
    pub last_cleaned_on: Option<String>,
    pub last_repaired_on: Option<String>,
    pub needs_repair: Option<bool>,
    pub condition_level: Option<String>,
    #[serde(default)]
    pub condition_issues: Vec<String>,
    pub fit_notes: Option<String>,
    pub alteration_notes: Option<String>,
    pub notes: Option<String>,
    pub summary: String,
    #[serde(default)]
    pub warnings: Vec<String>,
}

impl ItemPhotoAnalysisSuggestion {
    pub fn normalized(self) -> Self {
        Self {
            name: normalize_suggestion_text(self.name),
            category: normalize_suggestion_text(self.category),
            subcategory: normalize_suggestion_text(self.subcategory),
            brand: normalize_suggestion_text(self.brand),
            size: normalize_suggestion_text(self.size),
            color_primary: normalize_suggestion_text(self.color_primary),
            color_secondary: normalize_suggestion_text(self.color_secondary),
            material: normalize_suggestion_text(self.material),
            season: normalize_suggestion_text(self.season),
            usage_contexts: normalize_string_list(self.usage_contexts),
            formality: normalize_suggestion_text(self.formality),
            status: normalize_suggestion_text(self.status),
            lifecycle_state: normalize_suggestion_text(self.lifecycle_state),
            remembered_last_used: normalize_suggestion_text(self.remembered_last_used),
            recorded_use_dates: normalize_string_list(self.recorded_use_dates),
            production_date: normalize_suggestion_text(self.production_date),
            acquired_on: normalize_suggestion_text(self.acquired_on),
            purchase_price: normalize_suggestion_number(self.purchase_price),
            acquisition_source: normalize_suggestion_text(self.acquisition_source),
            provenance_type: normalize_suggestion_text(self.provenance_type),
            care_instructions: normalize_suggestion_text(self.care_instructions),
            last_cleaned_on: normalize_suggestion_text(self.last_cleaned_on),
            last_repaired_on: normalize_suggestion_text(self.last_repaired_on),
            needs_repair: self.needs_repair,
            condition_level: normalize_suggestion_text(self.condition_level),
            condition_issues: normalize_string_list(self.condition_issues),
            fit_notes: normalize_suggestion_text(self.fit_notes),
            alteration_notes: normalize_suggestion_text(self.alteration_notes),
            notes: normalize_suggestion_text(self.notes),
            summary: normalize_suggestion_text(Some(self.summary))
                .unwrap_or_else(|| "No analysis summary was produced.".to_string()),
            warnings: self
                .warnings
                .into_iter()
                .filter_map(|warning| normalize_suggestion_text(Some(warning)))
                .collect(),
        }
    }
}

fn normalize_suggestion_text(value: Option<String>) -> Option<String> {
    value.and_then(|value| {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}

fn normalize_string_list(values: Vec<String>) -> Vec<String> {
    let mut normalized = Vec::new();
    for value in values {
        let Some(trimmed) = normalize_suggestion_text(Some(value)) else {
            continue;
        };
        if !normalized.iter().any(|existing| existing == &trimmed) {
            normalized.push(trimmed);
        }
    }
    normalized
}

fn normalize_suggestion_number(value: Option<f64>) -> Option<f64> {
    value.filter(|value| value.is_finite())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Location {
    pub id: String,
    pub name: String,
    pub location_type: String,
    pub parent_id: Option<String>,
    pub notes: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewLocation {
    pub name: String,
    pub location_type: String,
    pub parent_id: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trip {
    pub id: String,
    pub name: String,
    pub destination: Option<String>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub trip_type: Option<String>,
    pub luggage_type: Option<String>,
    pub notes: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewTrip {
    pub name: String,
    pub destination: Option<String>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub trip_type: Option<String>,
    pub luggage_type: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateTripInput {
    pub name: String,
    pub destination: Option<String>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    pub trip_type: Option<String>,
    pub luggage_type: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Movement {
    pub id: String,
    pub item_id: String,
    pub from_location_id: Option<String>,
    pub to_location_id: Option<String>,
    pub reason: Option<String>,
    pub notes: Option<String>,
    pub moved_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveItemInput {
    pub to_location_id: Option<String>,
    pub reason: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MoveItemResult {
    pub item: Item,
    pub movement: Movement,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TripItem {
    pub id: String,
    pub trip_id: String,
    pub item_id: String,
    pub item_name: Option<String>,
    pub planned_day: Option<String>,
    pub status: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewTripItem {
    pub item_id: String,
    pub planned_day: Option<String>,
    pub status: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateTripItemInput {
    pub planned_day: Option<String>,
    pub status: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhysicalTag {
    pub id: String,
    pub tag_type: String,
    pub external_identifier: String,
    pub label: Option<String>,
    pub bound_entity_type: String,
    pub bound_entity_id: String,
    pub notes: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewPhysicalTag {
    pub tag_type: String,
    pub external_identifier: String,
    pub label: Option<String>,
    pub bound_entity_type: String,
    pub bound_entity_id: String,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdatePhysicalTagInput {
    pub tag_type: String,
    pub external_identifier: String,
    pub label: Option<String>,
    pub bound_entity_type: String,
    pub bound_entity_id: String,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvePhysicalTagInput {
    pub tag_type: String,
    pub external_identifier: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedPhysicalTag {
    pub tag: PhysicalTag,
    pub entity_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingApproval {
    pub id: String,
    pub pairing_code: String,
    pub requested_device_name: Option<String>,
    pub status: String,
    pub expires_at: String,
    pub consumed_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewPairingApproval {
    pub requested_device_name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompletePairingInput {
    pub pairing_code: String,
    pub display_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustedDevice {
    pub id: String,
    pub display_name: String,
    pub certificate_pem: String,
    pub certificate_fingerprint_sha256: String,
    pub status: String,
    pub paired_at: String,
    pub last_seen_at: Option<String>,
    pub revoked_at: Option<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustedDeviceBundle {
    pub device: TrustedDevice,
    pub certificate_pem: String,
    pub private_key_pem: String,
    pub ca_certificate_pem: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceSession {
    pub id: String,
    pub device_id: String,
    pub status: String,
    pub transport_kind: String,
    pub transport_address: Option<String>,
    pub started_at: String,
    pub last_heartbeat_at: String,
    pub expires_at: String,
    pub ended_at: Option<String>,
    pub end_reason: Option<String>,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RefreshDeviceSessionRequest {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionChallengeRequest {
    pub device_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionChallengeResponse {
    pub challenge: String,
    pub expires_in_seconds: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenDeviceSessionRequest {
    pub device_id: String,
    pub challenge: String,
    pub signature_der_hex: String,
    pub transport_kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transport_address: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenDeviceSessionInput {
    pub device_id: String,
    pub certificate_pem: String,
    pub transport_kind: String,
    pub transport_address: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceSessionLease {
    pub session: DeviceSession,
    pub session_token: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefreshDeviceSessionInput {
    pub session_token: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthSnapshot {
    pub item_count: i64,
    pub location_count: i64,
    pub trip_count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ItemFilter {
    pub query: Option<String>,
    pub category: Option<String>,
    pub brand: Option<String>,
    pub season: Option<String>,
    pub current_location_id: Option<String>,
    pub status: Option<String>,
}
