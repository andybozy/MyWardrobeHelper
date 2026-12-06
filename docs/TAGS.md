# Physical Tags

## Current stage

Backend groundwork is now implemented:

- physical tags are stored in SQLite
- a tag can bind to either an item or a location
- the backend can register a tag and resolve it by `(tag_type, external_identifier)`
- the JSON API supports listing, getting, registering, updating, deleting and resolving tags

The iPhone, iPad and Mac clients resolve registered tags manually. In **Tags**, choose the tag type, enter its external identifier and select **Resolve from Backend**.

The item or location must exist when the binding is saved. An unknown target returns HTTP 404. Binding to a record of the wrong kind or reusing an existing tag identity returns HTTP 409. MCP reports the same error codes.

## Product direction

Physical tags will allow quick resolution of either:

- an item
- a hierarchical storage location

Supported tag types:

- `nfc`
- `qr`
- `barcode`
- `other`

## Binding rules

- a tag binds to exactly one entity
- the bound entity can be either an item or a location
- the backend validates that the bound entity exists at registration time
- the backend remains the source of truth for resolution logic

Current backend fields:

- `tag_type`
- `external_identifier`
- `label`
- `bound_entity_type`
- `bound_entity_id`
- `notes`

## Current API surface

- `GET /api/v1/tags`
- `POST /api/v1/tags`
- `GET /api/v1/tags/:id`
- `PATCH /api/v1/tags/:id`
- `DELETE /api/v1/tags/:id`
- `POST /api/v1/tags/resolve`

Example resolve request:

```json
{
  "tag_type": "nfc",
  "external_identifier": "04-A2-88-FF"
}
```

Example resolve response:

```json
{
  "tag": {
    "id": "tag-1779739000000-0",
    "tag_type": "nfc",
    "external_identifier": "04-A2-88-FF",
    "label": "Overshirt NFC",
    "bound_entity_type": "item",
    "bound_entity_id": "item-1779738000000-0",
    "notes": null,
    "created_at": "2026-05-26 10:00:00",
    "updated_at": "2026-05-26 10:00:00"
  },
  "entity_name": "Corduroy Overshirt"
}
```

## Honest limitations

- Apple companions support manual lookup. Live NFC and QR/barcode camera scanning are deferred.
- Register, update and delete tag bindings through the backend API or MCP.

## Current MCP surface

The embedded MCP server now exposes:

- `wardrobe.list_tags`
- `wardrobe.get_tag`
- `wardrobe.register_physical_tag`
- `wardrobe.resolve_physical_tag`
- `wardrobe.update_physical_tag`
- `wardrobe.delete_physical_tag`

These tools call the same backend service layer used by the JSON API.

## Future examples

- scan a tag on a box to open the location and its contents
- scan a tag on a garment to open the item detail
- scan a tag on luggage to open the trip-related storage location
