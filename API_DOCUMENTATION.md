# Adventure Sheets API Documentation

**Base URL:** `http://localhost:8080/api/v1`

## Interactive Documentation & OpenAPI Specification

- **Swagger UI:** `http://localhost:8080/api/v1/swagger-ui/`
- **OpenAPI 3.0 JSON Spec:** `http://localhost:8080/api/v1/api-docs/openapi.json`

*(Catatan: Swagger UI dan OpenAPI JSON spec dinonaktifkan secara default di semua environment demi keamanan. Untuk mengaktifkannya, set `ENABLE_SWAGGER=true`).*

## Authentication

All protected user endpoints require a JWT Bearer token in the `Authorization` header:

```
Authorization: Bearer <token>
```

Tokens are issued on signup/login and expire after **30 days**.

### Admin Authentication

All administrative endpoints (such as `POST /import` and `POST /import/spell-classes`) require an admin token passed via the `X-Admin-Token` header:

```
X-Admin-Token: <ADMIN_TOKEN>
```

Alternatively, `Authorization: Bearer <ADMIN_TOKEN>` is also accepted. If `ADMIN_TOKEN` is not configured or left empty on the server, all admin endpoints strictly fail-closed (return `401 Unauthorized`).

All protected endpoints require a JWT Bearer token in the `Authorization` header:

```
Authorization: Bearer <token>
```

Tokens are issued on signup/login and expire after **30 days**.

### Error Responses

All errors return JSON:

```json
{
  "error": "Error message here"
}
```

| Status Code | Meaning |
|---|---|
| `400` | Bad Request |
| `401` | Unauthorized (missing/invalid token) |
| `403` | Forbidden (signup is closed on this server) |
| `404` | Not Found |
| `409` | Conflict (e.g. duplicate user or skill) |
| `500` | Internal Server Error |

---

## Health Check

### `GET /check_health`

Simple liveness probe.

**Auth:** None

**Response:** `200 OK`
```
Server Good
```

---

## Auth

### `POST /signup`

Create a new user account.

**Auth:** None

**Request Body:**
```json
{
  "username": "guan_yu",
  "email": "guanyu@shu.com",
  "password": "five_tiger_general"
}
```

| Field | Type | Required |
|---|---|---|
| `username` | string | Yes |
| `email` | string | Yes |
| `password` | string | Yes |

**Response:** `201 Created`
```json
{
  "token": "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9...",
  "user": {
    "id": "550e8400-e29b-41d4-a716-446655440000",
    "username": "guan_yu",
    "email": "guanyu@shu.com",
    "created_at": "2026-02-20T10:00:00Z"
  }
}
```

**Errors:**
- `400` — Invalid input format (malformed email, short password, empty username)
- `403` — Signup is closed (`ENABLE_SIGNUP=false`)
- `409` — User already exists (duplicate username or email)

---

### `POST /login`

Authenticate an existing user.

**Auth:** None

**Request Body:**
```json
{
  "email": "guanyu@shu.com",
  "password": "five_tiger_general"
}
```

| Field | Type | Required |
|---|---|---|
| `email` | string | Yes |
| `password` | string | Yes |

**Response:** `200 OK`
```json
{
  "token": "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9...",
  "user": {
    "id": "550e8400-e29b-41d4-a716-446655440000",
    "username": "guan_yu",
    "email": "guanyu@shu.com",
    "created_at": "2026-02-20T10:00:00Z"
  }
}
```

**Errors:**
- `401` — Invalid email or password

---

## Compendium

All compendium endpoints are read-only. They need no login, unless the server
runs with `REQUIRE_LOGIN=true`: then they answer `401` without a user token.

### `GET /classes`

List all classes.

**Query Parameters:**

| Param | Type | Required | Description |
|---|---|---|---|
| `source` | string | No | Filter by source slug (e.g. `PHB`) |
| `edition` | string | No | Filter by edition (e.g. `classic`) |

**Response:** `200 OK`
```json
[
  {
    "id": 1,
    "name": "Paladin",
    "source_slug": "PHB",
    "source_name": "Player's Handbook",
    "hit_die": 10,
    "proficiency_saves": ["wis", "cha"],
    "spellcasting_ability": "cha",
    "caster_progression": "1/2",
    "weapon_proficiencies": ["simple", "martial"],
    "armor_proficiencies": ["light", "medium", "heavy", "shield"],
    "skill_choices": {},
    "starting_equipment": {},
    "multiclass_requirements": {},
    "class_table": [],
    "spell_slots": [[2,0,0,0,0],[2,0,0,0,0],...],
    "additional_spells": [{"prepared":{"2":["divine smite|xphb"],"5":["find steed|xphb"]}}],
    "subclass_title": "Sacred Oath",
    "edition": null
  }
]
```

**Fields:**
- `source_slug` / `source_name` — Source badge fields joined from the `sources` table (`slug` and `full_name`). Use `source_slug` to filter to XPHB (`GET /classes?source=XPHB`); `source_name` is the human-readable label for display. The numeric `source_id` is not part of this list response.
- `class_table` — Raw `classTableGroups` from the source JSON (spell slot tables, channel divinity progression, etc.)
- `spell_slots` — Extracted `rowsSpellProgression` array; a 2D array of `[level][spell_level]` where `[character_level-1]` gives max slots per spell level (1–9 for full casters, 1–5 for half casters). `null` for non-spellcasters. Use this instead of hardcoding spell slot numbers.
- `additional_spells` — Always-prepared/known/innate spells granted by class features (e.g., Paladin's Divine Smite at level 2, Find Steed at level 5). These don't count against the spells-prepared limit.
- `tool_proficiencies` — Starting tool proficiencies (raw JSON, e.g. `["{@item Thieves' Tools|XPHB}"]` or `["any two tools of your choice"]`), or `null` if none.

---

### `GET /classes/{name}/{source}`

Get full class detail including all features and subclasses.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `name` | string | Class name (e.g. `Paladin`) |
| `source` | string | Source slug (e.g. `PHB`) |

**Example:** `GET /classes/Paladin/PHB`

**Response:** `200 OK`
```json
{
  "class": {
    "id": 1,
    "name": "Paladin",
    "source_slug": "PHB",
    "hit_die": 10,
    "proficiency_saves": ["wis", "cha"],
    "spellcasting_ability": "cha",
    "caster_progression": "1/2",
    "weapon_proficiencies": [],
    "armor_proficiencies": [],
    "skill_choices": {},
    "starting_equipment": {},
    "multiclass_requirements": null,
    "class_table": [],
    "spell_slots": [[2,0,0,0,0],[2,0,0,0,0],...],
    "additional_spells": null,
    "subclass_title": "Sacred Oath",
    "edition": null
  },
  "features": [
    {
      "id": 1,
      "name": "Divine Sense",
      "source_slug": "PHB",
      "class_name": "Paladin",
      "level": 1,
      "entries": [],
      "is_subclass_gate": false
    }
  ],
  "subclasses": [
    {
      "subclass": {
        "id": 1,
        "name": "Oath of Devotion",
        "short_name": "Devotion",
        "source_slug": "PHB",
        "class_name": "Paladin",
        "class_source": "PHB",
        "unlock_level": 3,
        "fluff_text": null,
        "fluff_image_url": null,
        "additional_spells": [{"prepared": {"3":["protection from evil and good","sanctuary"],"5":["lesser restoration","zone of truth"],...}}]
      },
      "features": [
        {
          "id": 1,
          "name": "Sacred Weapon",
          "source_slug": "PHB",
          "subclass_short_name": "Devotion",
          "subclass_source": "PHB",
          "class_name": "Paladin",
          "level": 3,
          "header": null,
          "entries": []
        }
      ]
    }
  ]
}
```

**Errors:**
- `404` — Class not found

**Notes:**
- `class.spell_slots` is a 2D JSON array: `spell_slots[character_level - 1]` gives the max spell slots for that level (e.g., `spell_slots[6]` for level 7).
- `class.additional_spells` lists class-granted spells that are always prepared/known (don't count against limit).
- Each `subclass.additional_spells` lists subclass-granted always-prepared spells (domain/oath/circle spells).

---

### `GET /spells`

Search spells. **Limit: 100 results.**

**Query Parameters:**

| Param | Type | Required | Description |
|---|---|---|---|
| `name` | string | No | Substring search (case-insensitive) |
| `source` | string | No | Filter by source slug |

**Example:** `GET /spells?name=smite&source=PHB`

**Response:** `200 OK`
```json
[
  {
    "id": 1,
    "name": "Divine Smite",
    "source_id": 1,
    "source_slug": "PHB",
    "source_name": "Player's Handbook",
    "level": 1,
    "school": "V",
    "casting_time": [{"number": 1, "unit": "bonus"}],
    "range": {"type": "point", "distance": {"type": "self"}},
    "components": {"v": true},
    "duration": [{"type": "instant"}],
    "entries": [],
    "entries_higher_lvl": null,
    "ritual": false,
    "concentration": false
  }
]
```

**Fields:**
- `source_slug` / `source_name` — Source badge fields joined from the `sources` table (`slug` and `full_name`). `source_slug` is what the `?source=` filter matches, so clients can request `GET /spells?source=XPHB`; `source_name` is the human-readable label. The numeric `source_id` is kept for backward compatibility.

---

### `GET /items`

Search items. **Limit: 100 results.**

**Query Parameters:**

| Param | Type | Required | Description |
|---|---|---|---|
| `name` | string | No | Substring search (case-insensitive) |
| `source` | string | No | Filter by source slug |

**Example:** `GET /items?name=longsword`

**Response:** `200 OK`
```json
[
  {
    "id": 1,
    "name": "Longsword",
    "source_id": 1,
    "source_slug": "PHB",
    "source_name": "Player's Handbook",
    "type": "M",
    "rarity": "none",
    "weight": "3",
    "value_cp": 1500,
    "damage": {"dmg1": "1d8", "dmgType": "S"},
    "armor_class": null,
    "properties": ["V"],
    "requires_attune": false,
    "entries": null,
    "is_magic": false
  }
]
```

**Fields:**
- `source_slug` / `source_name` — Source badge fields joined from the `sources` table (`slug` and `full_name`). `source_slug` is what the `?source=` filter matches, so clients can request `GET /items?source=XPHB`; `source_name` is the human-readable label. The numeric `source_id` is kept for backward compatibility.

---

### `GET /feats`

Search feats. **No result limit.**

**Query Parameters:**

| Param | Type | Required | Description |
|---|---|---|---|
| `name` | string | No | Substring search (case-insensitive) |
| `source` | string | No | Filter by source slug |

**Example:** `GET /feats?name=Alert`

**Response:** `200 OK`
```json
[
  {
    "id": 1,
    "name": "Alert",
    "source_id": 1,
    "source_slug": "PHB",
    "page": 165,
    "prerequisite": null,
    "ability": null,
    "skill_proficiencies": null,
    "resist": null,
    "additional_spells": null,
    "has_uses": false,
    "uses_formula": null,
    "recharge_on": null,
    "entries": ["Always on the lookout for danger..."]
  },
  {
    "id": 2,
    "name": "Alert",
    "source_id": 2,
    "source_slug": "XPHB",
    "page": 175,
    "prerequisite": null,
    "ability": null,
    "skill_proficiencies": null,
    "resist": null,
    "additional_spells": null,
    "has_uses": false,
    "uses_formula": null,
    "recharge_on": null,
    "entries": ["You have gained extraordinary awareness..."]
  }
]
```

---

### `GET /monsters`

Search monsters. **Limit: 50 results.**

**Query Parameters:**

| Param | Type | Required | Description |
|---|---|---|---|
| `name` | string | No | Substring search (case-insensitive) |
| `source` | string | No | Filter by source slug |

**Response:** `200 OK`
```json
[
  {
    "id": 1,
    "name": "Goblin",
    "source_id": 1,
    "size": ["S"],
    "type": "humanoid",
    "alignment": ["N", "E"],
    "ac": [{"ac": 15, "from": ["leather armor", "shield"]}],
    "hp_average": 7,
    "hp_formula": "2d6",
    "speed": {"walk": 30},
    "str": 8, "dex": 14, "con": 10,
    "int": 10, "wis": 8, "cha": 8,
    "skills": {"stealth": 6},
    "senses": ["darkvision 60 ft."],
    "passive": 9,
    "cr": "1/4",
    "traits": [],
    "actions": [],
    "reactions": null
  }
]
```

---

### `GET /races`

List races. **No result limit.**

**Query Parameters:**

| Param | Type | Required | Description |
|---|---|---|---|
| `name` | string | No | Substring search (case-insensitive) |
| `source` | string | No | Filter by source slug |

**Response:** `200 OK`
```json
[
  {
    "id": 1,
    "name": "Human",
    "source_id": 1,
    "size": ["M"],
    "speed": {"walk": 30},
    "ability_bonuses": [{"str": 1, "dex": 1, "con": 1, "int": 1, "wis": 1, "cha": 1}],
    "age_description": "Humans reach adulthood in their late teens...",
    "alignment_description": "Humans tend toward no particular alignment.",
    "skill_proficiencies": null,
    "language_proficiencies": [{"common": true, "anyStandard": 1}],
    "trait_tags": [],
    "entries": []
  }
]
```

---

### `GET /races/{race_id}/lineages`

Get available race lineages (Elven Lineages, Giant Ancestry, etc.) for a race.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `race_id` | integer | Race ID |

**Response:** `200 OK` — Array of lineage objects.
```json
[
  {
    "id": 1,
    "race_id": 1,
    "source_id": 1,
    "lineage_name": "High Elf",
    "lineage_type": "elven_lineage",
    "description": "Darkvision, and you know one cantrip of your choice...",
    "level_1_benefit": "Darkvision, and you know one cantrip of your choice...",
    "level_3_benefit": "See spell_data",
    "level_5_benefit": null,
    "spell_data": {"cantrip": "Prestidigitation", "level_3_spell": "Detect Magic", "level_5_spell": "Misty Step"},
    "ability_data": null
  },
  {
    "id": 2,
    "race_id": 1,
    "source_id": 1,
    "lineage_name": "Drow",
    "lineage_type": "elven_lineage",
    "description": "Darkvision, and you can cast faerie fire at will...",
    "level_1_benefit": "Darkvision, and you can cast faerie fire at will...",
    "level_3_benefit": null,
    "level_5_benefit": null,
    "spell_data": {"cantrip": "Dancing Lights", "level_3_spell": "Faerie Fire", "level_5_spell": "Darkness"},
    "ability_data": null
  },
  {
    "id": 3,
    "race_id": 1,
    "source_id": 1,
    "lineage_name": "Wood Elf",
    "lineage_type": "elven_lineage",
    "description": "Darkvision, and your walking speed increases...",
    "level_1_benefit": "Darkvision, and your walking speed increases...",
    "level_3_benefit": null,
    "level_5_benefit": null,
    "spell_data": {"cantrip": "Druidcraft", "level_3_spell": "Longstrider", "level_5_spell": "Pass Without Trace"},
    "ability_data": null
  }
]
```

**Notes:**
- `spell_data` stores **spell names** (not boolean flags) for lineages that grant spells.
- `cantrip` = name of the level-1 cantrip (e.g. `Prestidigitation`, `Dancing Lights`).
- `level_3_spell` / `level_5_spell` = spell names granted at character levels 3 and 5.
- `ability_data` is populated for lineages that grant a non-spell ability (e.g. Dragonborn damage type).

---

### `POST /characters/{id}/race-lineage`

Select a race lineage for a character (e.g. choose High Elf for an Elf character).

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Request Body:**
```json
{
  "race_lineage_id": 1,
  "spellcasting_ability": "int",
  "chosen_cantrip_id": 12,
  "chosen_cantrip_name": "Minor Illusion"
}
```

| Field | Type | Required | Description |
|---|---|---|---|
| `race_lineage_id` | integer | Yes | FK to `race_lineages` table |
| `spellcasting_ability` | string | No | Spellcasting ability for lineage spells: "int", "wis", or "cha" |
| `chosen_cantrip_id` | integer | No | ID of a Wizard cantrip to grant (High Elf or custom selection) |
| `chosen_cantrip_name` | string | No | Name of a Wizard cantrip to grant (High Elf or custom selection) |

**Response:** `200 OK` — The selected lineage record.
```json
{
  "id": 1,
  "character_id": "550e8400-e29b-41d4-a716-446655440000",
  "race_lineage_id": 1,
  "spellcasting_ability": "int",
  "selected_at": "2026-09-23T10:00:00Z"
}
```

**Errors:**
- `400` — Lineage does not match character's race
- `400` — Invalid `spellcasting_ability` (must be "int", "wis", or "cha")
- `400` — Invalid `chosen_cantrip_id` or `chosen_cantrip_name`
- `401` — Missing/invalid token
- `404` — Character not found or not owned by user

**Notes:**
- One lineage per character (upsert on `character_id`).
- `spellcasting_ability` determines which ability modifier is used for casting lineage spells.
- If `chosen_cantrip_id` or `chosen_cantrip_name` is provided, that cantrip is granted instead of the lineage's default cantrip.
- If the lineage grants a cantrip, it is automatically added to `character_spells`.
- Lineage spells at levels 3 and 5 are granted when the character reaches those levels via `PATCH /characters/{id}/classes/{class_id}`.
- `spellcasting_ability` stores the selected lineage spellcasting ability (`int`, `wis`, or `cha`); spell-calculation logic is not handled by this endpoint.

---

### `GET /backgrounds`

List backgrounds. **No result limit.****

**Query Parameters:**

| Param | Type | Required | Description |
|---|---|---|---|
| `name` | string | No | Substring search (case-insensitive) |
| `source` | string | No | Filter by source slug |

**Response:** `200 OK`
```json
[
  {
    "id": 1,
    "name": "Sage",
    "source_id": 1,
    "source_slug": "XPHB",
    "source_name": "Player Handbook (2024)",
    "skill_proficiencies": [{"arcana": true, "history": true}],
    "tool_proficiencies": [{"calligrapher's supplies": true}],
    "language_count": 0,
    "starting_equipment": {},
    "ability_bonuses": [
      {"choose": {"weighted": {"from": ["con","int","wis"], "weights": [2, 1]}}},
      {"choose": {"weighted": {"from": ["con","int","wis"], "weights": [1, 1, 1]}}}
    ],
    "grants_bonus_feat": true,
    "granted_feat_id": 42,
    "entries": [],
    "language_proficiencies": [{"anyStandard": 2}]
  }
]
```

**Fields:**
- `ability_bonuses` — Weighted choice format. Each element is a `"choose"` block with a `"weighted"` distribution. The player picks between the options (e.g. +2/+1 spread across two abilities, or +1/+1/+1 across all three). Abilities listed in `"from"` are the allowed pool.
- `granted_feat_id` — FK to the `feats` table, populated automatically from `{@feat ...}` references in the background's entries during import. `null` if the background grants no feat.
- `language_proficiencies` — Raw JSON array of language proficiency rules/choices (e.g. `[{"anyStandard": 2}]`), or `null` if none.

---

### `GET /optional-features`

List optional features (Fighting Styles, Eldritch Invocations, Metamagic, etc.). **Limit: 100 results.**

**Query Parameters:**

| Param | Type | Required | Description |
|---|---|---|---|
| `name` | string | No | Substring search (case-insensitive) |
| `source` | string | No | Filter by source slug |
| `feature_type` | string | No | Exact match on type code |

**Common `feature_type` values:**

| Code | Meaning |
|---|---|
| `EI` | Eldritch Invocation |
| `FS:F` | Fighting Style: Fighter |
| `FS:R` | Fighting Style: Ranger |
| `FS:P` | Fighting Style: Paladin |
| `MM` | Metamagic |
| `AI` | Artificer Infusion |
| `MV:B` | Maneuver: Battle Master |

**Example:** `GET /optional-features?feature_type=FS:P`

**Response:** `200 OK`
```json
[
  {
    "id": 1,
    "name": "Defense",
    "source_id": 1,
    "feature_type": "FS:P",
    "prerequisite": null,
    "entries": ["+1 bonus to AC while wearing armor."]
  }
]
```

---

## Characters (Auth Required)

All character endpoints require `Authorization: Bearer <token>`.
All operations are scoped to the authenticated user's characters.

### `POST /characters`

Create a new character.

The server calculates starting `max_hp` from the class hit die and Constitution modifier, plus the HP bonus of Tough, Boon of Fortitude, Dwarf (XPHB), Hill Dwarf (PHB), and Draconic Sorcerer.

The server keeps that bonus up to date when a feat, species, subclass, or class level changes, and moves `max_hp` and `current_hp` by the difference only. HP typed in by the player stays. For a character created before this feature, the first such change takes the current `max_hp` as already including the bonus. In `PUT /characters/{id}`, the difference is added to the `max_hp` that was sent, so clients should use the `max_hp` of the response.

**Request Body:**
```json
{
  "name": "Guan Yu",
  "class_id": 1,
  "race_id": 1,
  "subrace_id": null,
  "background_id": 1,
  "str": 16,
  "dex": 10,
  "con": 14,
  "int": 8,
  "wis": 12,
  "cha": 15,
  "max_hp": 12,
  "bonus_feat_id": null,
  "background_feat_id": null,
  "languages": ["common", "elvish", "draconic"],
  "skills": [
    { "skill": "arcana", "level": "proficiency", "source": "class" },
    { "skill": "history", "level": "expertise", "source": "background" }
  ]
}
```

| Field | Type | Required | Description |
|---|---|---|---|
| `name` | string | Yes | Character name |
| `class_id` | integer | Yes | Starting class (level 1, primary) |
| `race_id` | integer | No | Race FK |
| `subrace_id` | integer | No | Subrace FK |
| `background_id` | integer | No | Background FK |
| `str` | integer | Yes | Strength score |
| `dex` | integer | Yes | Dexterity score |
| `con` | integer | Yes | Constitution score |
| `int` | integer | Yes | Intelligence score |
| `wis` | integer | Yes | Wisdom score |
| `cha` | integer | Yes | Charisma score |
| `max_hp` | integer | No | *(Deprecated)* Ignored by server. Maximum hit points (`max_hp` and initial `current_hp`) are calculated on the server from class hit die maximum + Constitution modifier, bounded below at 1 |
| `bonus_feat_id` | integer | No | Feat ID to add if race grants one |
| `background_feat_id` | integer | No | Feat ID to add if background grants one |
| `languages` | array of strings | No | Array of language names (e.g. `["common", "elvish"]`) |
| `size` | string | No | `Tiny`, `Small`, `Medium`, `Large`, `Huge` or `Gargantuan`; left out = the size of the species |
| `skills` | array of objects | No | Optional skill proficiencies and expertise to assign during creation. Each object has `{ "skill": string, "level": "proficiency"|"expertise" (default: "proficiency"), "source": "class"|"background"|"species"|"feat"|"manual" (default: "manual") }`. Skill names must match one of the 18 standard skills (case-insensitive). Inserted in the same database transaction; if any skill name, level, or source is invalid, returns `400 Bad Request` and the character is not created. |

**Response:** `200 OK`
```json
{
  "id": "550e8400-e29b-41d4-a716-446655440000",
  "user_id": "660e8400-e29b-41d4-a716-446655440000",
  "name": "Guan Yu",
  "experience_pts": 0,
  "race_id": 1,
  "subrace_id": null,
  "background_id": 1,
  "str": 16, "dex": 10, "con": 14,
  "int": 8, "wis": 12, "cha": 15,
  "max_hp": 12,
  "current_hp": 12,
  "temp_hp": 0,
  "inspiration": false,
  "notes": null,
  "created_at": "2026-02-20T10:00:00Z",
  "updated_at": "2026-02-20T10:00:00Z",
  "languages": ["common", "elvish", "draconic"]
}
```

**Notes:** Also inserts into `character_classes` (class_id at level 1, is_primary=true) within a transaction.

---

### `GET /characters`

List all characters for the authenticated user.

**Response:** `200 OK` — Array of character objects (sorted by `updated_at DESC`).

---

### `GET /characters/{id}`

Get a single character by UUID.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Response:** `200 OK` — Single character object.

**Errors:**
- `404` — Character not found or not owned by user

---

### `GET /characters/{id}/sheet`

Get full character sheet with all derived statistics calculated in accordance with D&D 2024 (XPHB) rules.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Response:** `200 OK`

```json
{
  "character_id": "a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11",
  "name": "Thorin Oakenshield",
  "total_level": 3,
  "proficiency_bonus": 2,
  "abilities": {
    "str": { "score": 16, "modifier": 3 },
    "dex": { "score": 14, "modifier": 2 },
    "con": { "score": 14, "modifier": 2 },
    "int": { "score": 16, "modifier": 3 },
    "wis": { "score": 12, "modifier": 1 },
    "cha": { "score": 8, "modifier": -1 }
  },
  "initiative": 2,
  "armor_class": {
    "value": 12,
    "source": "unarmored",
    "armor": null,
    "shield": false
  },
  "hit_points": {
    "max": 20,
    "current": 20,
    "temp": 0
  },
  "saving_throws": [
    { "ability": "str", "modifier": 3, "proficient": false },
    { "ability": "dex", "modifier": 2, "proficient": false },
    { "ability": "con", "modifier": 2, "proficient": false },
    { "ability": "int", "modifier": 5, "proficient": true },
    { "ability": "wis", "modifier": 3, "proficient": true },
    { "ability": "cha", "modifier": -1, "proficient": false }
  ],
  "skills": [
    { "skill": "Acrobatics", "ability": "dex", "modifier": 2, "proficient": false, "expertise": false },
    { "skill": "Animal Handling", "ability": "wis", "modifier": 1, "proficient": false, "expertise": false },
    { "skill": "Arcana", "ability": "int", "modifier": 5, "proficient": true, "expertise": false },
    { "skill": "Athletics", "ability": "str", "modifier": 3, "proficient": false, "expertise": false },
    { "skill": "Deception", "ability": "cha", "modifier": -1, "proficient": false, "expertise": false },
    { "skill": "History", "ability": "int", "modifier": 5, "proficient": true, "expertise": false },
    { "skill": "Insight", "ability": "wis", "modifier": 1, "proficient": false, "expertise": false },
    { "skill": "Intimidation", "ability": "cha", "modifier": -1, "proficient": false, "expertise": false },
    { "skill": "Investigation", "ability": "int", "modifier": 3, "proficient": false, "expertise": false },
    { "skill": "Medicine", "ability": "wis", "modifier": 1, "proficient": false, "expertise": false },
    { "skill": "Nature", "ability": "int", "modifier": 3, "proficient": false, "expertise": false },
    { "skill": "Perception", "ability": "wis", "modifier": 1, "proficient": false, "expertise": false },
    { "skill": "Performance", "ability": "cha", "modifier": -1, "proficient": false, "expertise": false },
    { "skill": "Persuasion", "ability": "cha", "modifier": -1, "proficient": false, "expertise": false },
    { "skill": "Religion", "ability": "int", "modifier": 3, "proficient": false, "expertise": false },
    { "skill": "Sleight of Hand", "ability": "dex", "modifier": 2, "proficient": false, "expertise": false },
    { "skill": "Stealth", "ability": "dex", "modifier": 6, "proficient": true, "expertise": true },
    { "skill": "Survival", "ability": "wis", "modifier": 1, "proficient": false, "expertise": false }
  ],
  "passive_perception": 11,
  "spellcasting": [
    {
      "class_id": 1,
      "class_name": "Wizard",
      "ability": "int",
      "save_dc": 13,
      "attack_bonus": 5
    }
  ]
}
```

**Errors:**
- `400` — Malformed UUID
- `401` — Unauthorized
- `404` — Character not found or not owned by user

---

### `PUT /characters/{id}`

Update a character.

**Request Body:** Same general shape as create, with additions:

```json
{
  "name": "Guan Yu",
  "class_id": 17,
  "subclass_id": 192,
  "race_id": 1,
  "subrace_id": null,
  "background_id": 1,
  "str": 16,
  "dex": 10,
  "con": 14,
  "int": 8,
  "wis": 12,
  "cha": 15,
  "max_hp": 94,
  "current_hp": 94,
  "temp_hp": 0,
  "experience_pts": 23000,
  "inspiration": false,
  "notes": null,
  "death_saves_successes": null,
  "death_saves_failures": null,
  "cp": null,
  "sp": null,
  "ep": null,
  "gp": null,
  "pp": null,
  "languages": ["common", "elvish"]
```

| Field | Type | Required | Description |
|---|---|---|---|
| `name` | string | Yes | Character name |
| `class_id` | integer | No | Set/change primary class. Inserts or updates the `character_classes` row and marks it as primary. |
| `subclass_id` | integer | No | Set/change subclass on the primary class. Validates the subclass belongs to that class and the level requirement is met. |
| `experience_pts` | integer | Yes | Total XP |
| `race_id` | integer | No | Race FK |
| `subrace_id` | integer | No | Subrace FK |
| `background_id` | integer | No | Background FK |
| `str`-`cha` | integer | Yes | Ability scores |
| `max_hp` | integer | Yes | Max hit points (must be >= 1) |
| `current_hp` | integer | Yes | Current hit points (clamped to `0..=max_hp`) |
| `temp_hp` | integer | Yes | Temporary hit points (default `0`, cannot be negative) |
| `inspiration` | boolean | No | Inspiration flag (null = keep current) |
| `notes` | string | No | Notes (null = keep current) |
| `death_saves_successes` | integer | No | Death save successes (null = keep current) |
| `death_saves_failures` | integer | No | Death save failures (null = keep current) |
| `cp`-`pp` | integer | No | Currency amounts (null = keep current) |
| `languages` | array of strings | No | Array of language names (null = keep current) |
| `size` | string | No | `Tiny` to `Gargantuan` (null = keep current, empty string = use the size of the species) |

**Response:** `200 OK` — Updated character object.

**Errors:**
- `400` — Subclass not found for this class, or level requirement not met
- `400` — Character has no primary class (when setting subclass)
- `404` — Character not found or access denied

**Notes:**
- `class_id` and `subclass_id` can be used together to change both class and subclass in one call.
- If you only want to change the subclass, send `"subclass_id": <id>` without `class_id`.
- For multiclass level/subclass adjustments, use `PATCH /characters/{id}/classes/{class_id}` instead.

---

### `DELETE /characters/{id}`

Delete a character and all related data (feats, spells, inventory cascade).

**Response:** `204 No Content`

**Errors:**
- `404` — Character not found or access denied

---

### `GET /characters/{id}/actions`

Aggregates all combat actions for a character into D&D Beyond-style buckets (all, attack, action, bonus_action, reaction, other, limited_use).

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Response:** `200 OK`
```json
{
  "all": [],
  "attack": [
    {
      "name": "Longsword",
      "source": null,
      "description": "[\"V\"]",
      "range": null,
      "hit_bonus": "+5",
      "damage": "1d8 + 3",
      "max_uses": null,
      "current_uses": null,
      "reset_type": null,
      "time": [{"number": 1, "unit": "action"}]
    }
  ],
  "action": [],
  "bonus_action": [],
  "reaction": [],
  "other": [],
  "limited_use": []
}
```

---

## Character Classes & Leveling (Auth Required)

### `GET /characters/{id}/classes`

List all classes for a character, including subclass info.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Response:** `200 OK`
```json
[
  {
    "class_id": 17,
    "class_name": "Paladin",
    "class_source": "XPHB",
    "level": 3,
    "is_primary": true,
    "subclass_id": 192,
    "subclass_name": "Oath of Glory",
    "subclass_short_name": "Glory",
    "subclass_source": "XPHB"
  }
]
```

**Notes:**
- The primary class is listed first.
- `subclass_*` fields are `null` until a subclass is assigned via `PATCH`.
- Use `class_name` + `class_source` to call `GET /classes/{name}/{source}` and get all class/subclass features.
- Then filter the subclass's `features[]` by `level <= character's level` to get the features available at that level.

**Errors:**
- `404` — Character not found or not owned by user

---

### `POST /characters/{id}/classes`

Add a new class to a character (Multiclassing). Validates that the character meets the ability score prerequisites (score ≥ 13) for the new class **and for all currently owned classes** per D&D 2024 / XPHB Chapter 2 rules.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Request Body:**
```json
{
  "class_id": 2,
  "ignore_prerequisites": false
}
```

| Field | Type | Required | Description |
|---|---|---|---|
| `class_id` | integer | Yes | Class ID to add |
| `ignore_prerequisites` | boolean | No | When `true`, bypasses all multiclass ability score prerequisites (for DMs who waive prerequisite rules). Total level 20 cap and duplicate class 409 rejection still apply. Default: `false`. |

**Response:** `200 OK` — Updated character object.

**Errors:**
- `400` — Character does not meet multiclass requirements for the target class or an already-owned class (e.g. `"Fighter requires Strength 13 or Dexterity 13"` or `"Monk requires Dexterity 13 and Wisdom 13"`), or total level exceeds 20.
- `409` — Character already has this class.

---

### `PATCH /characters/{id}/classes/{class_id}`

Update a character's level in a specific class and optionally assign a subclass. Validates that the level is between 1 and 20, that the total character level does not exceed 20, and that the subclass unlock level requirement has been met. If `subclass_id` is omitted, the currently chosen subclass is preserved. Reaching or leaving level 20 also applies or reverts any applicable level 20 ability score increases.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |
| `class_id` | integer | Class FK |

**Request Body:**
```json
{
  "level": 3,
  "subclass_id": 5
}
```

**Response:** `200 OK` — Updated character object.

**Errors:**
- `400` — Total character level exceeds 20, or level not in 1..=20.
- `400` — Subclass level requirement not met (e.g., subclass unlocks at level 3, but `level` provided is 2).

---

### `POST /characters/{id}/classes/{class_id}/level-up`

Level up a character class by exactly 1 level. When a class reaches level 20, any applicable level 20 ability score increases (and any resulting max HP from Constitution) are applied automatically and included in `hp_gain.feature_bonus`.

- Character must already have the class (404 otherwise).
- Class level and total character level cannot exceed 20 (400 if exceeded).
- HP is gained per XPHB Chapter 2:
  - `average`: `die_size / 2 + 1` (d6: 4, d8: 5, d10: 6, d12: 7).
  - `roll`: client-provided `hp_roll` (1..=die_size).
  - `auto`: server-rolled die (1..=die_size).
  - Gain is `(base + con_modifier).max(1)`.
  - `max_hp` and `current_hp` both increase by `gained` (`current_hp` clamped to `new_max_hp`).
- Subclass: optional `subclass_id`. If provided, must belong to the class and the new level must be ≥ unlock level. If omitted, existing subclass is preserved. If unselected when reaching the subclass unlock level, `subclass_pending` is `true`.
- Total hit dice pool increases by 1 for this class's die size.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |
| `class_id` | integer | Class ID to level up |

**Request Body:**
```json
{
  "hp_method": "average",
  "subclass_id": 10
}
```

| Field | Type | Required | Description |
|---|---|---|---|
| `hp_method` | string | Yes | `"average"`, `"roll"`, or `"auto"` |
| `hp_roll` | integer | Conditional | Required for `"roll"`, must be omitted for `"average"` and `"auto"` (1..=die_size) |
| `subclass_id` | integer | No | Subclass ID to select or update |

**Response `200 OK`:**
```json
{
  "character": { "...": "...entire Character object..." },
  "class": {
    "class_id": 1,
    "level_before": 2,
    "level_after": 3,
    "subclass_id": 10,
    "subclass_pending": false
  },
  "hp_gain": {
    "method": "average",
    "base": 6,
    "con_modifier": 2,
    "gained": 8,
    "feature_bonus": 0,
    "new_max_hp": 28,
    "new_current_hp": 28
  },
  "hit_dice": {
    "con_modifier": 2,
    "dice": [
      {
        "die_size": 10,
        "total": 3,
        "expended": 0,
        "remaining": 3
      }
    ]
  }
}
```

| Status | Description |
|---|---|
| `200 OK` | Class leveled up successfully |
| `400 Bad Request` | Level cap exceeded (total or class > 20), invalid `hp_roll`, or subclass requirements not met |
| `401 Unauthorized` | Missing or invalid bearer token |
| `404 Not Found` | Character not found, unowned, or character does not have this class |
| `500 Internal Server Error` | Database error |

---

### `POST /characters/{id}/classes/{class_id}/level-down`

Lowers one class to a lower level and removes what the dropped levels gave. If the class was level 20, any server-applied level 20 ability score increases and resulting max HP are also reverted.

- Every dropped level takes away the fixed HP gain `die_size / 2 + 1 + con_modifier` (at least 1), whatever the level-up rolled. Max HP never drops below 1, and current HP is lowered to the new maximum when it is above it.
- ASI choices of this class above the new level are undone: ability scores, the feat (including any ability score increase it granted), and the max HP that a Constitution increase added.
- Feats, weapon masteries, expertise, proficiencies, and spells granted by this class above the new level are removed; proficiencies with `grant_key` `feat:<class_id>:<level>:<what>` above the new level are also removed (or downgraded from expertise to proficiency).
- The subclass is removed when the new level is below its unlock level.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |
| `class_id` | integer | Class FK |

**Request Body:**
```json
{
  "level": 3
}
```

| Field | Type | Required | Description |
|---|---|---|---|
| `level` | integer | Yes | New class level, at least 1 and lower than the current class level |

**Response:** `200 OK`
```json
{
  "character": { "...": "...entire Character object..." },
  "class_id": 1,
  "level_before": 4,
  "level_after": 3,
  "hp_lost": 11,
  "removed": ["11 HP of max HP", "ASI Lv 4: +1 STR, +1 CON removed", "Fighter level 4 to 3"],
  "warnings": []
}
```

| Field | Type | Description |
|---|---|---|
| `hp_lost` | integer | Max HP taken away |
| `removed` | array of strings | Human-readable list of what was removed; clients should not parse them |
| `warnings` | array of strings | Things the server could not trace to the class, for the player to review; clients should not parse them |

**Errors:**
- `400` — `level` below 1, or not lower than the current class level.
- `401` — Missing or invalid token.
- `404` — Character not found or owned by another user, or the character does not have this class.
- `422` — Body is not valid JSON for this request.

---

### `DELETE /characters/{id}/classes/{class_id}`

Removes a secondary class and everything it gave. No request body.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |
| `class_id` | integer | Class FK |

**Response:** `200 OK` — Same shape as `POST /characters/{id}/classes/{class_id}/level-down`, with `level_after` set to `0`.

**Errors:**
- `400` — The class is the primary class, or the only class.
- `401` — Missing or invalid token.
- `404` — Character not found or owned by another user, or the character does not have this class.

---

## Character Feats (Auth Required)

### `GET /characters/{id}/feats`

List all feats for a character.

**Response:** `200 OK`
```json
[
  {
    "id": 1,
    "character_id": "550e8400-...",
    "feat_id": 5,
    "chosen_ability": "cha",
    "uses_remaining": 3,
    "uses_max": 3,
    "recharge_on": "long_rest",
    "source_type": "level",
    "gained_at_level": 4
  }
]
```

---

### `POST /characters/{id}/feats`

Add a feat to a character. Automatically resolves `uses_max` and `recharge_on` from the feat definition.

**Request Body:**
```json
{
  "feat_id": 5,
  "chosen_ability": "cha",
  "source_type": "level",
  "gained_at_level": 4
}
```

| Field | Type | Required | Default | Description |
|---|---|---|---|---|
| `feat_id` | integer | Yes | — | FK to feats table |
| `chosen_ability` | string | No | null | Which ASI the player chose |
| `source_type` | string | No | `"level"` | `"level"`, `"background"`, `"species"`, `"bonus"` |
| `gained_at_level` | integer | No | null | Character level when feat was taken |

**Response:** `200 OK` — Single character feat object.

**Errors:**
- `404` — Feat not found

---

### `DELETE /characters/{id}/feats/{feat_id}`

Remove a feat from a character.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |
| `feat_id` | integer | Feat FK (not the character_feats row ID) |

**Response:** `204 No Content`

---

### `GET /characters/{id}/available-feats`

Get a list of feats that are available for the character to choose from. Filters out feats whose prerequisites are not met (e.g., ability score requirements, class level, race, or spellcasting capability).

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Response:** `200 OK` — Array of available `Feat` objects.

---

### `POST /characters/{id}/asi-choice`

Apply an Ability Score Improvement (ASI) or choose a Feat for a given character level-up. Increasing Constitution via ASI also increases max HP (and current HP if above 0) by the Constitution modifier delta multiplied by total character level. `POST /characters/{id}/classes/{class_id}/level-down` and removing the class take that HP away again.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Request Body:**
```json
{
  "bump_str": 0,
  "bump_dex": 2,
  "bump_con": 0,
  "bump_int": 0,
  "bump_wis": 1,
  "bump_cha": 0,
  "feat_id": null,
  "source_type": "level"
}
```

*Note: Provide `bump_*` properties whose sum is <= 2, OR provide `feat_id` optionally paired with a single `bump_*` of `+1` (no negative values; `"A feat raises ability scores by at most 1"`).*

| Field | Type | Required | Default | Description |
|---|---|---|---|---|
| `bump_str` | integer | No | `0` | Bonus to Strength (+1 or +2) |
| `bump_dex` | integer | No | `0` | Bonus to Dexterity (+1 or +2) |
| `bump_con` | integer | No | `0` | Bonus to Constitution (+1 or +2) |
| `bump_int` | integer | No | `0` | Bonus to Intelligence (+1 or +2) |
| `bump_wis` | integer | No | `0` | Bonus to Wisdom (+1 or +2) |
| `bump_cha` | integer | No | `0` | Bonus to Charisma (+1 or +2) |
| `feat_id` | integer | No | `null` | Choose a feat instead of ASI |
| `source_type` | string | No | `"asi"` | Context of the feat/ASI choice |

**Response:** `200 OK` — Updated character object.

**Errors:**
- `400` — Cannot increase ability scores by more than 2
- `400` — `A feat raises ability scores by at most 1` (when `feat_id` is paired with negative bumps or total > 1)
- `400` — Level is not a valid ASI level for this class (checked against class's `asi_levels`)
- `400` — ASI choice already exists for this level (prevents double-spending)
- `404` — Feat or Character not found

---

### `GET /characters/{id}/asi-history`

Get the history of all ASI/feat choices a character has made, ordered by level.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Response:** `200 OK`
```json
[
  {
    "id": 1,
    "character_id": "550e8400-...",
    "level": 4,
    "bump_str": 2,
    "bump_dex": 0,
    "bump_con": 0,
    "bump_int": 0,
    "bump_wis": 0,
    "bump_cha": 0,
    "feat_id": null,
    "created_at": "2026-07-20T10:00:00Z"
  }
]
```

**Fields:**
- `level` — Character level at which this ASI/feat was taken
- `bump_*` — The ability score increases applied
- `feat_id` — If the choice was a feat instead of ASI, this references the feat

---

### `GET /characters/{id}/optional-features`

List the class options picked for a character (Eldritch Invocations, Metamagic).

**Response:** `200 OK`
```json
[
  {
    "optional_feature_id": 12,
    "name": "Armor of Shadows",
    "source_slug": "XPHB",
    "feature_type": "EI",
    "entries": ["You can cast Mage Armor on yourself for free."],
    "class_id": 9,
    "gained_at_level": 1,
    "choice": null
  }
]
```

---

### `PUT /characters/{id}/optional-features`

Replace all class options of a character. Lowering or removing the class takes back the options gained above the new level.

**Request Body:**
```json
{
  "features": [
    { "optional_feature_id": 12, "class_id": 9, "gained_at_level": 1, "choice": null }
  ]
}
```

**Response:** `200 OK` — The saved list, as in `GET`.

**Errors:**
- `400` — The same `(optional_feature_id, choice)` pair (case-insensitive) is picked twice, `choice is too long` (> 100 characters), or the character does not have that class level
- `404` — Character or optional feature not found

---

### `GET /characters/{id}/progression`

Get the character's full progression manifest — a list of decision points for each level 1–20. Shows which ASI, weapon mastery, and other choices are available, pending, or already completed.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Response:** `200 OK`
```json
{
  "character_id": "550e8400-...",
  "total_level": 6,
  "class_name": "Fighter",
  "class_source": "XPHB",
  "decision_points": [
    {
      "level": 1,
      "choice_type": "weapon_mastery",
      "required_count": 3,
      "current_choices": [
        { "id": "weapon_mastery:1", "description": "Cleave" },
        { "id": "weapon_mastery:2", "description": "Push" }
      ],
      "status": "partial"
    },
    {
      "level": 4,
      "choice_type": "asi",
      "required_count": 1,
      "current_choices": [
        { "id": "asi:1", "description": "Str +2" }
      ],
      "status": "complete"
    },
    {
      "level": 6,
      "choice_type": "asi",
      "required_count": 1,
      "current_choices": [],
      "status": "pending"
    }
  ]
}
```

**Fields:**

| Field | Type | Description |
|---|---|---|
| `total_level` | integer | Sum of all class levels for the character |
| `class_name` | string | Primary class name |
| `class_source` | string | Primary class source slug |
| `decision_points[]` | array | One entry per level where a choice is available |

**Decision Point Fields:**

| Field | Type | Description |
|---|---|---|
| `level` | integer | Character level |
| `choice_type` | string | `"asi"` or `"weapon_mastery"` |
| `required_count` | integer | Number of choices needed at this level |
| `current_choices` | array | Existing choices already recorded |
| `status` | string | `"pending"`, `"partial"`, or `"complete"` |

**Choice Detail Fields:**

| Field | Type | Description |
|---|---|---|
| `id` | string | Identifier in the form `"asi:{id}"`, `"feat:{id}"`, `"character_feat:{id}"` or `"weapon_mastery:{id}"` |
| `description` | string | Human-readable summary of what was chosen |

**How ASI levels are determined:**
- ASI levels come from the class's `asi_levels` column (per-class, e.g. Fighter `[4,6,8,12,14,16,19]`, Rogue `[4,8,10,12,16,18]`)
- Choices are matched from `character_asi_choices` and `character_feats` (ASI-sourced) by level

**How Weapon Mastery levels are determined:**
- Parsed from the class's `class_table` JSONB — detects levels where the mastery count changes
- For Fighter, mastery count increases at levels 1, 4, 11, and 17
- Choices are matched from `character_weapon_masteries` by level

---

## Character Spells (Auth Required)

### `GET /characters/{id}/spells`

List all spells for a character.

**Response:** `200 OK`
```json
[
  {
    "character_id": "550e8400-...",
    "spell_id": 12,
    "is_prepared": true
  }
]
```

---

### `POST /characters/{id}/spells`

Add a spell to a character.

**Request Body:**
```json
{
  "spell_id": 12,
  "is_prepared": false
}
```

| Field | Type | Required | Default | Description |
|---|---|---|---|---|
| `spell_id` | integer | Yes | — | FK to spells table |
| `is_prepared` | boolean | No | `false` | Whether spell is prepared |

**Response:** `200 OK` — Single character spell object.

---

### `PUT /characters/{id}/spells/{spell_id}`

Toggle prepared status for a spell.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |
| `spell_id` | integer | Spell FK |

**Request Body:**
```json
{
  "is_prepared": true
}
```

**Response:** `200 OK` — Updated character spell object.

**Errors:**
- `404` — Character spell not found

---

### `DELETE /characters/{id}/spells/{spell_id}`

Remove a spell from a character.

**Response:** `204 No Content`

---

## Character Inventory (Auth Required)

### `GET /characters/{id}/inventory`

List all inventory items for a character.

**Response:** `200 OK`
```json
[
  {
    "id": 1,
    "character_id": "550e8400-...",
    "item_id": 42,
    "quantity": 1,
    "is_equipped": true,
    "is_attuned": false,
    "notes": null
  }
]
```

---

### `POST /characters/{id}/inventory`

Add an item to a character's inventory.

**Request Body:**
```json
{
  "item_id": 42,
  "quantity": 1,
  "is_equipped": true,
  "is_attuned": false,
  "notes": "Starting equipment"
}
```

| Field | Type | Required | Default | Description |
|---|---|---|---|---|
| `item_id` | integer | Yes | — | FK to items table |
| `quantity` | integer | No | `1` | Stack count |
| `is_equipped` | boolean | No | `false` | Whether item is equipped |
| `is_attuned` | boolean | No | `false` | Whether item requires/has attunement active |
| `notes` | string | No | null | Player notes for this item |

**Response:** `200 OK` — Single inventory item object.

---

### `PUT /characters/{id}/inventory/{inventory_id}`

Update an inventory item. **Partial update** — only provided fields are changed, omitted fields keep their current value.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |
| `inventory_id` | integer | Inventory row ID (not item_id) |

**Request Body:**
```json
{
  "quantity": 3,
  "is_equipped": false,
  "is_attuned": null,
  "notes": null
}
```

| Field | Type | Required | Description |
|---|---|---|---|
| `quantity` | integer | No | New quantity (null = keep current) |
| `is_equipped` | boolean | No | New equipped state (null = keep current) |
| `is_attuned` | boolean | No | New attuned state (null = keep current) |
| `notes` | string | No | New notes (null = keep current) |

**Response:** `200 OK` — Updated inventory item object.

**Errors:**
- `404` — Inventory item not found

---

### `DELETE /characters/{id}/inventory/{inventory_id}`

Remove an item from inventory.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |
| `inventory_id` | integer | Inventory row ID |

**Response:** `204 No Content`

---

## Resource Tracking (Auth Required)

### `PATCH /characters/{id}/death-saves`

Update death save successes or failures. Both `successes` and `failures` are optional, but if provided must be between 0 and 3.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Request Body:**
```json
{
  "successes": 1,
  "failures": 0
}
```

**Responses:**
- `200 OK` — Updated character object.
- `400 Bad Request` — Values outside 0..=3 range.

---

### `GET /characters/{id}/conditions`

Get the active conditions for a character.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Response:** `200 OK`
```json
{
  "conditions": ["Poisoned", "Prone"],
  "exhaustion": 0
}
```

**Errors:**
- `400 Bad Request` — Malformed UUID.
- `401 Unauthorized` — Missing or invalid token.
- `404 Not Found` — Character not found or belongs to another user.

---

### `PUT /characters/{id}/conditions`

Replace the active conditions for a character. Names are matched case-insensitively with surrounding whitespace trimmed, deduplicated in first-seen order, and stored with canonical spelling (`Blinded`, `Charmed`, `Deafened`, `Exhaustion`, `Frightened`, `Grappled`, `Incapacitated`, `Invisible`, `Paralyzed`, `Petrified`, `Poisoned`, `Prone`, `Restrained`, `Stunned`, `Unconscious`).

`exhaustion` (`0..=6`) is optional in the request body:
- When provided, `exhaustion > 0` ensures `"Exhaustion"` is in `conditions` (appended if absent), while `0` removes it.
- When omitted, `"Exhaustion"` in `conditions` keeps the stored level (or sets it to `1` if it was `0`), and omitting `"Exhaustion"` sets `exhaustion` to `0`.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Request Body:**
```json
{
  "conditions": ["Poisoned"],
  "exhaustion": 0
}
```

**Response:** `200 OK`
```json
{
  "conditions": ["Poisoned"],
  "exhaustion": 0
}
```

**Errors:**
- `400 Bad Request` — Unknown condition name (`unknown condition: <name>`) or invalid exhaustion (`exhaustion must be between 0 and 6`).
- `401 Unauthorized` — Missing or invalid token.
- `404 Not Found` — Character not found or belongs to another user.
- `422 Unprocessable Entity` — Invalid JSON body.

---

### `GET /characters/{id}/concentration`

Get the active concentration spell for a character.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Response:** `200 OK`
```json
{
  "spell_id": 12
}
```
Returns `{ "spell_id": null }` when the character is not concentrating on a spell.

**Errors:**
- `400 Bad Request` — Malformed UUID.
- `401 Unauthorized` — Missing or invalid token.
- `404 Not Found` — Character not found or belongs to another user.

---

### `PUT /characters/{id}/concentration`

Set or clear the active concentration spell for a character. Passing `null` (or omitting `spell_id`) clears concentration.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Request Body:**
```json
{
  "spell_id": 12
}
```

**Response:** `200 OK`
```json
{
  "spell_id": 12
}
```

**Errors:**
- `400 Bad Request` — Unknown spell (`unknown spell: <id>`).
- `401 Unauthorized` — Missing or invalid token.
- `404 Not Found` — Character not found or belongs to another user.
- `422 Unprocessable Entity` — Invalid JSON body.

---

### `GET /characters/{id}/spell-slots`

Get all spell slots for a character that have been expended.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Response:** `200 OK`
```json
[
  {
    "character_id": "550e8400-...",
    "slot_level": 1,
    "expended": 2
  }
]
```

---

### `GET /characters/{id}/spell-slots/{level}`

Get the expended spell slot status for a specific spell level.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |
| `level` | integer | Spell slot level (1-9) |

**Response:** `200 OK`
```json
{
  "character_id": "550e8400-...",
  "slot_level": 1,
  "expended": 2
}
```

---

### `PATCH /characters/{id}/spell-slots/{level}`

Update expended spell slots for a specific spell level.

The value must stay within `0..=max`, where `max` is the number of slots the character has at that level. A level the character has no slots for returns `400`. When the maximum cannot be computed (for example the character has no spellcasting class), the range check is skipped.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |
| `level` | integer | Spell slot level (1-9) |

**Request Body:**
```json
{
  "expended": 2
}
```

**Response:** `200 OK` — Updated character spell slot object.

**Errors:**
- `400 Bad Request` — `expended` is negative, exceeds the maximum for that level, or the character has no slots at that level.

---

### `GET /characters/{id}/spellcasting/slots`

Get the full spell slot picture for a character: how many slots each spell level has, how many are expended, and the Pact Magic slots.

Unlike `GET /characters/{id}/spell-slots`, this endpoint reports the **maximum** for each level, so a client can show "2 of 4 remaining".

**Which table applies:**
- `"none"` — the character has no regular spellcasting class.
- `"class"` — a single spellcasting class (or a non-caster class whose chosen subclass grants spellcasting, e.g. Scholar, Eldritch Knight, Arcane Trickster); its own class or subclass slot table applies.
- `"multiclass"` — two or more regular spellcasting classes (including third-caster subclasses); the combined *Multiclass Spellcaster* table applies.

*Note on Third-Caster Subclasses (1/3 casters):*
- Eldritch Knight and Arcane Trickster contribute `floor(level / 3)` to the combined multiclass caster level per `adventure_sheet_json/data/book/book-xphb.json`, Chapter 2, *Spell Slots* (line 6362): a third of the class levels, rounded down.
- **Assumption for Scholar (Tactician):** Scholar is a 1/3 caster whose slot table is identical to third-casters (`[0,0,0,0]` at levels 1-2, 2 slots at level 3, maxing at level 4 slots). It contributes `floor(level / 3)` to the multiclass caster level. Scholar is not explicitly named in the official XPHB rules, so treating its multiclass contribution as `floor(level / 3)` is an engineering assumption based on its subclass table groups data shape.
- A class with a third-caster subclass only counts as a spellcaster when that subclass is chosen and the class level is at or above the subclass unlock level (level 3). A Tactician without Scholar or below level 3 does not contribute to spellcasting slots or the spellcasting sheet.

`caster_level` holds the class level for a single spellcasting class and the combined caster level for a multiclass character. It is `null` when no caster level applies or when it cannot be computed.

Pact Magic (Warlock) is tracked separately and never contributes to `caster_level`; it appears only in `pact_magic`. A Warlock and a Wizard therefore keep independent slot pools.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Response:** `200 OK`
```json
{
  "table": "class",
  "caster_level": 3,
  "slots": [
    { "level": 1, "max": 4, "expended": 1, "remaining": 3 },
    { "level": 2, "max": 2, "expended": 0, "remaining": 2 }
  ],
  "pact_magic": null
}
```

| Field | Type | Description |
|---|---|---|
| `table` | string | `"none"`, `"class"` or `"multiclass"` |
| `caster_level` | integer \| null | Class level for a single class, combined caster level for a multiclass character; `null` when not applicable or not computable |
| `slots` | array | Only spell levels that have at least one slot, in ascending order |
| `pact_magic` | object \| null | Pact Magic slots: `class_id`, `slot_level`, `max`, `expended`, `remaining` |

**Errors:**
- `400 Bad Request` — Malformed UUID.
- `401 Unauthorized` — Missing or invalid bearer token.
- `404 Not Found` — Character not found, or it belongs to another user.

---

### `PATCH /characters/{id}/spellcasting/pact-slots`

Update the number of expended Pact Magic slots.

Pact Magic slots are tracked separately from regular spell slots, so this endpoint only touches the Pact Magic pool. The value must stay within `0..=max`, where `max` comes from the character's Warlock class table.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Request Body:**
```json
{
  "expended": 1
}
```

| Field | Type | Required | Description |
|---|---|---|---|
| `expended` | integer | Yes | Number of expended Pact Magic slots, `0..=max` |

**Response:** `200 OK` — The same shape as `GET /characters/{id}/spellcasting/slots`.

**Errors:**
- `400 Bad Request` — Character does not have Pact Magic, or `expended` is outside `0..=max`.
- `401 Unauthorized` — Missing or invalid bearer token.
- `404 Not Found` — Character not found, or it belongs to another user.

---

### `GET /characters/{id}/hit-dice`

Get character hit dice breakdown (total, expended, remaining) and Constitution modifier.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Response:** `200 OK`
```json
{
  "con_modifier": 2,
  "dice": [
    {
      "die_size": 6,
      "total": 3,
      "expended": 1,
      "remaining": 2
    }
  ]
}
```

---

### `PATCH /characters/{id}/hit-dice/{size}`

Update expended hit dice for a specific die size.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |
| `size` | integer | Die size (6, 8, 10, or 12) |

**Request Body:**
```json
{
  "expended": 1
}
```

Set (not increment) the number of hit dice expended for that die size.

**Response:** `200 OK` — Updated character hit dice object.

| Status | Description |
|---|---|
| `200 OK` | Expended count updated |
| `400 Bad Request` | `expended` is negative, the character has no hit dice of that size, or `expended` exceeds the character's total for that size |
| `401 Unauthorized` | Missing or invalid bearer token |
| `404 Not Found` | Character not found, or it belongs to another user |
| `422 Unprocessable Entity` | JSON body failed validation |
| `500 Internal Server Error` | Database error |

---

### `PATCH /characters/{id}/features/{feat_id}`

Update the remaining uses for a specific feature.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |
| `feat_id` | integer | Feat FK |

**Request Body:**
```json
{
  "uses_remaining": 0
}
```

**Response:** `200 OK` — Updated character feat object.

---

### `GET /characters/{id}/resources`

List all dynamic resource pools currently tracked for a character, ordered by `resource_name`. Returns `[]` when no pools have been modified (a pool without a row is considered full).

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Response:** `200 OK`
```json
[
  {
    "character_id": "550e8400-e29b-41d4-a716-446655440000",
    "resource_name": "Rage",
    "uses_remaining": 1,
    "reset_on": "long_rest"
  }
]
```

| Status | Description |
|---|---|
| `200 OK` | List of resource pools |
| `401 Unauthorized` | Missing or invalid bearer token |
| `404 Not Found` | Character not found, or it belongs to another user |

---

### `PATCH /characters/{id}/resources/{resource_name}`

Update the remaining uses for a generic dynamic resource pool (e.g., class features or custom pools).

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |
| `resource_name` | string | Name of the resource pool |

**Request Body:**
```json
{
  "uses_remaining": 2,
  "reset_on": "short_rest"
}
```
`reset_on` is optional (`"short_rest"` or `"long_rest"`). If omitted or `null`, any existing `reset_on` value for that pool is preserved.

**Response:** `200 OK` — Updated resource pool object (`character_id`, `resource_name`, `uses_remaining`, `reset_on`).

---

## Resting (Auth Required)

### `POST /characters/{id}/short-rest`

Perform a short rest: optionally spend hit dice, optionally heal, and refresh features that recharge on a short rest. Hit dice spent are recorded in `character_hit_dice`; healing is clamped to `max_hp`. Pact Magic slots are restored by a short rest; regular spell slots are not. Dynamic resource pools with `reset_on = "short_rest"` are also cleared.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Request Body:**
```json
{
  "healing": "rolls",
  "hit_dice": [
    { "die_size": 6, "count": 2, "rolls": [4, 3] }
  ]
}
```

| Field | Type | Required | Description |
|---|---|---|---|
| `healing` | string | yes | `none` (spend dice, no HP regained), `auto` (server rolls the dice) or `rolls` (client supplies `rolls`) |
| `hit_dice` | array | no | Dice to spend; omitted or empty means no dice spent |
| `hit_dice[].die_size` | integer | yes | Die size the character owns (d6/d8/d10/d12) |
| `hit_dice[].count` | integer | yes | Number of dice of that size, must be >= 1 and <= remaining |
| `hit_dice[].rolls` | integer[] | conditional | Required when `healing` is `rolls`; length must equal `count`, each value in `1..=die_size`. Must be omitted for `none` and `auto` |

Healing per die follows XPHB Short Rest rules (variantrules.json p. 373): `max(1, roll + CON modifier)`.

**Response:** `200 OK`
```json
{
  "character": { "id": "…", "current_hp": 16, "max_hp": 20, "…": "…" },
  "healing": {
    "total": 11,
    "dice": [
      { "die_size": 6, "roll": 4, "con_modifier": 2, "healed": 6 },
      { "die_size": 6, "roll": 3, "con_modifier": 2, "healed": 5 }
    ]
  },
  "hit_dice": {
    "con_modifier": 2,
    "dice": [{ "die_size": 6, "total": 3, "expended": 2, "remaining": 1 }]
  }
}
```

| Status | Description |
|---|---|
| `200 OK` | Short rest applied |
| `400 Bad Request` | Validation failure: unknown die size, `count` above remaining, `count` < 1, duplicate `die_size`, `rolls` missing/mismatched/out of range |
| `401 Unauthorized` | Missing or invalid bearer token |
| `404 Not Found` | Character not found, or it belongs to another user |
| `422 Unprocessable Entity` | JSON body failed validation |
| `500 Internal Server Error` | Database error |

On any `400` the request is rejected before the transaction commits, so hit dice, HP and feature uses are left unchanged.

---

### `POST /characters/{id}/long-rest`

Perform a long rest. Fully heals the character, resets all spell slots (including Pact Magic slots), resets features that recharge on a short/long rest, resets hit dice to 0 expended, clears all dynamic resource pools, and reduces `exhaustion` by 1 (removing `"Exhaustion"` from `conditions` when it reaches `0`).

Note: Under D&D rules (XPHB Long Rest), a character must have at least 1 Hit Point to start a Long Rest. If `current_hp < 1`, returns `400 Bad Request`.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Request Body:** None

**Response:** `200 OK` — Updated character object.

| Status | Description |
|---|---|
| `200 OK` | Long rest applied successfully |
| `400 Bad Request` | Character must have at least 1 Hit Point to start a Long Rest, or malformed UUID |
| `401 Unauthorized` | Missing or invalid bearer token |
| `404 Not Found` | Character not found, or it belongs to another user |
| `500 Internal Server Error` | Database error |

---

## Combat

These four endpoints implement the **D&D 2024 (XPHB) table-combat rules**. All require a bearer token and check character ownership.

---

### `POST /characters/{id}/damage`

Apply damage to a character.

- Damage is first absorbed by **Temporary Hit Points** (non-stacking, higher wins).
- Remaining damage reduces `current_hp`; HP floored at 0.
- **Instant Death**: if a single hit's raw HP loss ≥ `max_hp`, the character dies immediately.
- If `current_hp` drops from > 0 to 0, death saves are **reset** and the character becomes **dying**.
- Hitting a dying character adds failure(s): 2 on a critical hit, 1 otherwise. 3 failures → dead.
- Returns `400` if the character is already **dead** or if `amount < 1`.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Request Body:**
```json
{
  "amount": 5,
  "critical": false
}
```

| Field | Type | Required | Description |
|---|---|---|---|
| `amount` | integer | Yes | Damage points (≥ 1) |
| `critical` | boolean | No | Whether this is a critical hit (adds 2 failures at 0 HP instead of 1) |

**Response `200 OK`:**
```json
{
  "character": { "...": "...entire Character object..." },
  "status": "conscious",
  "death_saves": { "successes": 0, "failures": 0 },
  "result": {
    "absorbed_by_temp_hp": 0,
    "hp_lost": 5,
    "instant_death": false,
    "death_save_failures_added": 0
  }
}
```

`status` is one of `"conscious"`, `"dying"`, `"stable"`, `"dead"`.

| Status | Description |
|---|---|
| `200 OK` | Damage applied successfully |
| `400 Bad Request` | Amount < 1, or character is already dead |
| `401 Unauthorized` | Missing or invalid bearer token |
| `404 Not Found` | Character not found, or it belongs to another user |
| `500 Internal Server Error` | Database error |

**Example — 20 damage on a max_hp=20 character (Instant Death):**
```json
// Request: POST /characters/{id}/damage  { "amount": 20 }
{
  "character": { "current_hp": 0, "..." : "..." },
  "status": "dead",
  "death_saves": { "successes": 0, "failures": 0 },
  "result": {
    "absorbed_by_temp_hp": 0,
    "hp_lost": 20,
    "instant_death": true,
    "death_save_failures_added": 0
  }
}
```

**Example — 20 damage on a dying character (hp_lost drops to 0 HP):**
```json
// Request: POST /characters/{id}/damage  { "amount": 5 }  (character was at hp=5)
{
  "character": { "current_hp": 0, "death_saves_successes": 0, "death_saves_failures": 0, "..." : "..." },
  "status": "dying",
  "death_saves": { "successes": 0, "failures": 0 },
  "result": {
    "absorbed_by_temp_hp": 0,
    "hp_lost": 5,
    "instant_death": false,
    "death_save_failures_added": 0
  }
}
```

---

### `POST /characters/{id}/heal`

Apply healing to a character.

- Healing revives a **dying** character at 1 HP and clears death saves.
- Healing is clamped at `max_hp`.
- Returns `400` if `amount < 1`.

**Request Body:**
```json
{ "amount": 5 }
```

**Response `200 OK`:**
```json
{
  "character": { "current_hp": 10, "..." : "..." },
  "status": "conscious",
  "death_saves": { "successes": 0, "failures": 0 },
  "result": {
    "healed": 5,
    "revived": false
  }
}
```

`revived: true` when the character was dying/stable at 0 HP and is now conscious.

| Status | Description |
|---|---|
| `200 OK` | Healing applied successfully |
| `400 Bad Request` | Amount < 1 |
| `401 Unauthorized` | Missing or invalid bearer token |
| `404 Not Found` | Character not found |
| `500 Internal Server Error` | Database error |

---

### `POST /characters/{id}/temp-hp`

Apply temporary hit points.

- **Non-stacking**: temp HP does not combine. New value replaces old only when `new > current` (XPHB p. 371).
- Pass `replace: true` to unconditionally force the new value.
- Returns `400` if `amount < 1`.

**Request Body:**
```json
{ "amount": 8 }
```

| Field | Type | Required | Description |
|---|---|---|---|
| `amount` | integer | Yes | Temp HP to grant (≥ 1) |
| `replace` | boolean | No | Force-replace even if new ≤ current (default `false`) |

**Response `200 OK`:**
```json
{
  "character": { "temp_hp": 8, "..." : "..." },
  "status": "conscious",
  "death_saves": { "successes": 0, "failures": 0 },
  "result": {
    "previous": 3,
    "current": 8,
    "replaced": true
  }
}
```

`replaced: false` when the new amount was ≤ current and `replace` was not true (old value is kept).

| Status | Description |
|---|---|
| `200 OK` | Temp HP applied (or not, if current was already higher) |
| `400 Bad Request` | Amount < 1 |
| `401 Unauthorized` | Missing or invalid bearer token |
| `404 Not Found` | Character not found |
| `500 Internal Server Error` | Database error |

---

### `POST /characters/{id}/death-saves/roll`

Roll (or record) a death saving throw for a **dying** character.

- Only valid when `current_hp = 0` and the character is not yet stable or dead. Returns `400` otherwise.
- Accepts an explicit `roll` (1–20) from the client, or auto-generates one server-side if omitted.
- **Natural 1**: adds 2 failures.
- **2–9**: adds 1 failure.
- **10–19**: adds 1 success.
- **Natural 20**: revives with 1 HP, clears all death saves.
- **3 successes** → stable.
- **3 failures** → dead.

**Request Body:**
```json
{ "roll": 20 }
```

| Field | Type | Required | Description |
|---|---|---|---|
| `roll` | integer | No | Explicit d20 result (1–20). Omit to let the server roll. |

**Response `200 OK` — natural 20 (revived):**
```json
{
  "character": { "current_hp": 1, "death_saves_successes": 0, "death_saves_failures": 0, "..." : "..." },
  "status": "conscious",
  "death_saves": { "successes": 0, "failures": 0 },
  "result": {
    "roll": 20,
    "outcome": "critical_success",
    "became_stable": false,
    "died": false
  }
}
```

`outcome` is one of: `"critical_success"` (nat 20), `"success"` (10–19), `"failure"` (2–9), `"critical_failure"` (nat 1).

Once a character is **stable** or **dead**, further rolls return `400`.

| Status | Description |
|---|---|
| `200 OK` | Death save rolled and applied |
| `400 Bad Request` | Character is not dying (conscious / stable / dead), or roll out of range |
| `401 Unauthorized` | Missing or invalid bearer token |
| `404 Not Found` | Character not found |
| `500 Internal Server Error` | Database error |

---

## Admin

These endpoints require the admin token. Send it as `X-Admin-Token: <token>`
(an `Authorization: Bearer <token>` header is also accepted). Without it both
endpoints return `401`. The token is read from `ADMIN_TOKEN` in the server's
`.env`.

### `POST /import`

Bulk import D&D data from a 5etools-format JSON file. Supports: classes, class features, subclasses, subclass features, races, subraces, backgrounds, spells, items, monsters, feats, optional features.

**Request Body:** The raw JSON content of a 5etools data file (e.g. `class-paladin.json`, `races.json`, or a homebrew file).

**Request Headers:**
```
Content-Type: application/json
X-Admin-Token: <admin token>
```

**Response:** `200 OK` (empty body on success)

**Notes:**
- All inserts use upsert (`ON CONFLICT ... DO UPDATE`), safe to re-run.
- Body size limit: **50 MB** on the admin routes (the global limit is 5 MB; see `src/routes/mod.rs`).
- **Every importer runs on every call.** The request body is passed to the
  feat, class, race, background, spell, item, monster and optional-feature
  importers at once, and each one reads only the keys it recognises. A file
  whose keys overlap game data is therefore unsafe to send: `class/foundry.json`
  (`class`, `classFeature`, `subclass`, `subclassFeature`) and
  `spells/foundry.json` (`spell`) would be ingested as real game data. Send
  only pure data files.
- There is **no transaction** around an import. A failure part-way through
  leaves earlier work committed.
- For multi-file imports, import in this order (this is what `import.sh` does):
  1. Core data (`feats.json`, `races.json`, `backgrounds.json`)
  2. Class files (`class/class-*.json`)
  3. Spell files (`spells/spells-*.json`)
  4. `optionalfeatures.json`
  5. Item files (`items-base.json`, then `items.json`)
  6. `spells/sources.json` via `POST /import/spell-classes` (last, see below)

  Monster files (`bestiary/*.json`) are not imported; monster import is
  deferred.

**Bulk import script:** `./import.sh` at the repository root reads
`ADMIN_TOKEN` and `PORT` from `.env`, sends the ordered list above with the
`X-Admin-Token` header, and stops at the first failure. Run
`./import.sh --dry-run` to print the plan without sending anything.

---

### `POST /import/spell-classes`

Import spell-to-class mappings from the `spells/sources.json` file. This populates the `spell_classes` join table so you can query which spells belong to which class.

**Request Body:** The raw JSON content of `spells/sources.json`.

**Request Headers:**
```
Content-Type: application/json
X-Admin-Token: <admin token>
```

**Response:** `200 OK` (empty body on success)

**Notes:**
- Must be called **after** spells and classes are already imported. Rows
  referring to a spell or class that does not exist yet are skipped silently
  (`Err(_) => continue`), so running this first leaves gaps with no error.
- Processes both `class` and `classVariant` entries.
- Uses `ON CONFLICT DO NOTHING`, safe to re-run.

---

## Route Summary

| Method | Path | Auth | Description |
|---|---|---|---|
| `GET` | `/check_health` | No | Health check |
| `POST` | `/signup` | No | Create account |
| `POST` | `/login` | No | Authenticate |
| `GET` | `/classes` | No | List classes |
| `GET` | `/classes/{name}/{source}` | No | Class detail |
| `GET` | `/spells` | No | Search spells |
| `GET` | `/items` | No | Search items |
| `GET` | `/monsters` | No | Search monsters |
| `GET` | `/races` | No | Search races |
| `GET` | `/backgrounds` | No | Search backgrounds |
| `GET` | `/optional-features` | No | Search optional features |
| `GET` | `/characters` | Yes | List my characters |
| `POST` | `/characters` | Yes | Create character |
| `GET` | `/characters/{id}` | Yes | Get character |
| `PUT` | `/characters/{id}` | Yes | Update character |
| `DELETE` | `/characters/{id}` | Yes | Delete character |
| `GET` | `/characters/{id}/actions` | Yes | Get character actions |
| `GET` | `/characters/{id}/feats` | Yes | List character feats |
| `POST` | `/characters/{id}/feats` | Yes | Add feat |
| `DELETE` | `/characters/{id}/feats/{feat_id}` | Yes | Remove feat |
| `GET` | `/characters/{id}/spells` | Yes | List character spells |
| `POST` | `/characters/{id}/spells` | Yes | Add spell |
| `PUT` | `/characters/{id}/spells/{spell_id}` | Yes | Toggle prepared |
| `DELETE` | `/characters/{id}/spells/{spell_id}` | Yes | Remove spell |
| `GET` | `/characters/{id}/inventory` | Yes | List inventory |
| `POST` | `/characters/{id}/inventory` | Yes | Add item |
| `PUT` | `/characters/{id}/inventory/{inv_id}` | Yes | Update item |
| `DELETE` | `/characters/{id}/inventory/{inv_id}` | Yes | Remove item |
| `GET` | `/characters/{id}/classes` | Yes | List character classes with subclass info |
| `POST` | `/characters/{id}/classes` | Yes | Add class (multiclass) |
| `POST` | `/characters/{id}/classes/{class_id}/level-up` | Yes | Level up a class by 1 level |
| `PATCH` | `/characters/{id}/classes/{class_id}` | Yes | Update class level/subclass |
| `PATCH` | `/characters/{id}/death-saves` | Yes | Update death saves |
| `GET` | `/characters/{id}/conditions` | Yes | Get active conditions |
| `PUT` | `/characters/{id}/conditions` | Yes | Replace active conditions |
| `GET` | `/characters/{id}/concentration` | Yes | Get active concentration spell |
| `PUT` | `/characters/{id}/concentration` | Yes | Set or clear concentration spell |
| `GET` | `/characters/{id}/spell-slots` | Yes | List expended spell slots |
| `GET` | `/characters/{id}/spell-slots/{level}` | Yes | Get expended spell slot by level |
| `PATCH` | `/characters/{id}/spell-slots/{level}` | Yes | Update expended spell slots |
| `GET` | `/characters/{id}/spellcasting/slots` | Yes | Get spell slot maximums, expended counts and Pact Magic |
| `PATCH` | `/characters/{id}/spellcasting/pact-slots` | Yes | Update expended Pact Magic slots |
| `PATCH` | `/characters/{id}/hit-dice/{size}` | Yes | Update expended hit dice |
| `PATCH` | `/characters/{id}/features/{feat_id}` | Yes | Update feature uses |
| `GET` | `/characters/{id}/resources` | Yes | List generic resource pools |
| `PATCH` | `/characters/{id}/resources/{resource_name}` | Yes | Update generic resource pool uses |
| `POST` | `/characters/{id}/short-rest` | Yes | Perform short rest |
| `POST` | `/characters/{id}/long-rest` | Yes | Perform long rest |
| `POST` | `/characters/{id}/damage` | Yes | Apply damage |
| `POST` | `/characters/{id}/heal` | Yes | Apply healing |
| `POST` | `/characters/{id}/temp-hp` | Yes | Apply temporary hit points |
| `POST` | `/characters/{id}/death-saves/roll` | Yes | Roll a death saving throw |
| `GET` | `/characters/{id}/available-feats` | Yes | Get feats available to character |
| `POST` | `/characters/{id}/asi-choice` | Yes | Increase ability scores or pick feat |
| `GET` | `/characters/{id}/asi-history` | Yes | Get ASI/feat choice history |
| `GET` | `/characters/{id}/progression` | Yes | Get character progression manifest |
| `GET` | `/characters/{id}/proficiencies` | Yes | List character proficiencies |
| `POST` | `/characters/{id}/proficiencies` | Yes | Add/update proficiency or expertise |
| `PATCH` | `/characters/{id}/proficiencies/{prof_id}` | Yes | Change proficiency type |
| `DELETE` | `/characters/{id}/proficiencies/{prof_id}` | Yes | Remove proficiency |
| `POST` | `/import` | No | Bulk import data |
| `POST` | `/import/spell-classes` | No | Import spell-class mappings |

---

## Race Options (Frontend contract)

These endpoints expose race/subrace selectable options (cantrips, bonus feats, variable traits) and allow saving a character's selections.

### `GET /races/{name}/{source}/options`

Response 200 (array of race options):
```json
[
  {
    "id": 42,
    "race_id": 3,
    "subrace_id": null,
    "source_id": 1,
    "option_type": "cantrip",
    "choices": [{"name":"shillelagh"},{"name":"minor illusion"}],
    "min_choose": 1,
    "max_choose": 1,
    "note": "Pick one cantrip"
  }
]
```

Notes:
- `choices` === `null` means free-form choice (frontend must still enforce min/max).
- Frontend should display choices and enforce `min_choose`/`max_choose`.

### `POST /characters/{character_id}/race-options`

Save a player's selection for a race option.

Request body (single choice):
```json
{ "race_option_id": 42, "selection": { "name": "shillelagh" } }
```
Multi-choice example:
```json
{ "race_option_id": 99, "selection": [{"name":"mending"},{"name":"guidance"}] }
```

Response 200 (persisted selection):
```json
{
  "id": 7,
  "character_id": "550e8400-e29b-41d4-a716-446655440000",
  "race_option_id": 42,
  "selection": { "name": "shillelagh" }
}
```

Errors:
- `400` — invalid selection, violates min/max or not in choices
- `401` — missing/invalid token
- `404` — character not found, belongs to another user, or race option not found

---

## Character Proficiencies (Auth Required)

### `GET /characters/{id}/proficiencies`

List all manually assigned proficiencies and expertise for a character.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Response:** `200 OK`
```json
[
  {
    "id": 1,
    "character_id": "550e8400-e29b-41d4-a716-446655440000",
    "category": "skill",
    "name": "athletics",
    "proficiency_type": "proficiency",
    "source": "class"
  },
  {
    "id": 2,
    "character_id": "550e8400-...",
    "category": "saving_throw",
    "name": "wisdom",
    "proficiency_type": "expertise",
    "source": "manual"
  }
]
```

---

### `POST /characters/{id}/proficiencies`

Add or update a proficiency/expertise entry. Uses upsert — if the same `(category, name)` already exists for this character, the `proficiency_type` and `source` are updated. Direct upgrade to expertise is allowed even if not proficient yet.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |

**Request Body:**
```json
{
  "category": "skill",
  "name": "athletics",
  "proficiency_type": "expertise",
  "source": "class",
  "grant_key": null
}
```

| Field | Type | Required | Default | Description |
|---|---|---|---|---|
| `category` | string | Yes | — | `"saving_throw"`, `"skill"`, or `"tool"` |
| `name` | string | Yes | — | Lowercase name (e.g. `"athletics"`, `"wisdom"`, `"calligrapher's supplies"`). For `"skill"`, must be one of the 18 standard skills. |
| `proficiency_type` | string | No | `"proficiency"` | `"proficiency"` (or `"proficient"`) or `"expertise"` |
| `source` | string | No | `"manual"` | `"class"`, `"background"`, `"species"`, `"feat"`, or `"manual"` |
| `grant_key` | string or null | No | `null` | Key of the choice that granted this proficiency; `feat:<class_id>:<level>:<what>` means a feat taken by that class at that level, while `feat:background:<what>` and `feat:species:<what>` come from origin feats and are never removed on level-down |

**Response:** `200 OK` — Single proficiency object.

**Errors:**
- `400` — Invalid category, invalid skill name, invalid proficiency_type, or invalid source value

**Notes:**
- `tool` is used for background-granted tool proficiencies (e.g. `Calligrapher's Supplies` from the Sage background).
- Tool proficiencies are **not** subject to the skill-duplicate/replacement rule; they are idempotent upserts.

---

### `PATCH /characters/{id}/proficiencies/{prof_id}`

Change the proficiency_type of an existing entry.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |
| `prof_id` | integer | Proficiency row ID |

**Request Body:**
```json
{
  "proficiency_type": "expertise"
}
```

**Response:** `200 OK` — Updated proficiency object.

**Errors:**
- `404` — Character proficiency not found

---

### `DELETE /characters/{id}/proficiencies/{prof_id}`

Remove a proficiency entry.

**Path Parameters:**

| Param | Type | Description |
|---|---|---|
| `id` | UUID | Character ID |
| `prof_id` | integer | Proficiency row ID |

**Response:** `204 No Content`

**Errors:**
- `404` — Character proficiency not found

---

## Class Resources (Frontend contract)

Endpoint returns computed resources like Channel Divinity uses and Lay on Hands pool for a given level.

### `GET /classes/{name}/{source}/resources/{level}`

Example: `GET /classes/Paladin/PHB/resources/11`

Response 200:
```json
{
  "class_name":"Paladin",
  "source":"PHB",
  "level": 11,
  "lay_on_hands_pool": 55,
  "channel_divinity_uses": 2,
  "subclass_options": [
    {
      "gate_feature_id": 210,
      "gate_feature_name": "Sacred Oath",
      "choices": [
        {"subclass_feature_id": 501, "name": "Oath of Devotion"},
        {"subclass_feature_id": 502, "name": "Oath of the Ancients"}
      ]
    }
  ]
}
```

Notes:
- `lay_on_hands_pool` is computed as `level * 5` for paladins.
- `channel_divinity_uses` is read from the class `class_table` progression.
- **Spell slots** per level are available from `GET /classes/{name}/{source}` → `class.spell_slots[level-1]`. No need to hardcode them.
- **Free spells** that are always prepared and don't count against the limit are in `class.additional_spells` (class-level) and each subclass's `subclass.additional_spells`. The `prepared` key indicates spells always prepared; `known` for always known; `innate` for innate casting.

---

## Character Proficiencies - Skill Validation & Batching (Auth Required)

### `GET /characters/{id}/proficiencies/skills`
Returns the list of skill names (lowercase) already known by the character. Useful for the UI picker so it can disable skills that are already selected.

**Headers:**
- `Authorization: Bearer <token>`

**Response `200 OK`:**
```json
[
  "stealth",
  "perception",
  "athletics"
]
```

### `POST /characters/{id}/proficiencies/batch`
Adds multiple proficiencies at once in a single request. If a skill is a duplicate, the system skips it without raising an error (replacement handling is expected to be done by the frontend). Only proficiencies that were successfully added are returned.

**Headers:**
- `Authorization: Bearer <token>`
- `Content-Type: application/json`

**Request Body:**
```json
[
  {"category": "skill", "name": "Stealth", "proficiency_type": "proficiency", "grant_key": null},
  {"category": "skill", "name": "Perception", "proficiency_type": "proficiency", "grant_key": null}
]
```

**Response `200 OK`:**
```json
[
  {
    "id": 102,
    "character_id": "uuid-character",
    "category": "skill",
    "name": "perception",
    "proficiency_type": "proficiency"
  }
]
```
*(Note: "Stealth" is not returned because it is already known/duplicate)*

### Error Handling on `POST /characters/{id}/proficiencies`
If the frontend tries to add a skill the character already knows via the standard (non-batch) endpoint, the backend returns a **409 Conflict** error to trigger the D&D 2024 Replacement rule:

**Response `409 Conflict`:**
```json
{
  "error": "DUPLICATE_SKILL_REPLACEMENT_REQUIRED: Skill 'stealth' is already known (type: proficiency). Pick another skill as a replacement per the 2024 rules."
}
```
