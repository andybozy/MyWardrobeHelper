use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A nullable PATCH member distinguishes omission from an explicit JSON null.
#[derive(Debug, Default, PartialEq)]
pub enum Change<T> {
    #[default]
    Missing,
    Clear,
    Set(T),
}

impl<T> Change<T> {
    pub fn is_missing(&self) -> bool {
        matches!(self, Self::Missing)
    }

    pub fn apply(self, previous: Option<T>) -> Option<T> {
        match self {
            Self::Missing => previous,
            Self::Clear => None,
            Self::Set(value) => Some(value),
        }
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Change<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(match Option::<T>::deserialize(deserializer)? {
            Some(value) => Self::Set(value),
            None => Self::Clear,
        })
    }
}

impl<T: Serialize> Serialize for Change<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Set(value) => value.serialize(serializer),
            Self::Clear => serializer.serialize_none(),
            Self::Missing => Err(serde::ser::Error::custom(
                "an omitted PATCH field has no JSON value",
            )),
        }
    }
}

fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct PatchItemRequest {
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub category: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub subcategory: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub brand: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub size: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub color_primary: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub color_secondary: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub material: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub season: Change<String>,
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub usage_contexts: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub formality: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub status: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub lifecycle_state: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub current_location_id: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub remembered_last_used: Change<String>,
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub recorded_use_dates: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub production_date: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub acquired_on: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub purchase_price: Change<f64>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub acquisition_source: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub provenance_type: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub care_instructions: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub last_cleaned_on: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub last_repaired_on: Change<String>,
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub needs_repair: Option<bool>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub condition_level: Change<String>,
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub condition_issues: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub fit_notes: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub alteration_notes: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub notes: Change<String>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct PatchTripRequest {
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub destination: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub start_date: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub end_date: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub trip_type: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub luggage_type: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub notes: Change<String>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct PatchPhysicalTagRequest {
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub tag_type: Option<String>,
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub external_identifier: Option<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub label: Change<String>,
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub bound_entity_type: Option<String>,
    #[serde(deserialize_with = "present", skip_serializing_if = "Option::is_none")]
    pub bound_entity_id: Option<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub notes: Change<String>,
}

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct PatchTripItemRequest {
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub planned_day: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub status: Change<String>,
    #[serde(skip_serializing_if = "Change::is_missing")]
    pub notes: Change<String>,
}
