use sim_core::game_definition::{
    CHANGE_SET_SCHEMA, DefinitionError, DefinitionOperation, GAME_DEFINITION_SCHEMA,
    GameDefinition, GamePackage, Mc2OwnedInputs, SemanticCatalog, SemanticDescriptor, SemanticId,
    SemanticValue, default_catalog, engine_capabilities, load_mc2_owned,
};
use std::process::ExitCode;

pub(crate) enum DefinitionSource {
    Portable(std::path::PathBuf),
    Campaign {
        package: std::path::PathBuf,
        owner_cache: Option<std::path::PathBuf>,
    },
    Owner(Mc2OwnedInputs),
    Workspace(std::path::PathBuf),
}

struct DefinitionRequest {
    source: DefinitionSource,
    id: Option<SemanticId>,
    limit: usize,
    cursor: Option<String>,
}

pub(crate) fn run() -> ExitCode {
    let arguments = std::env::args().collect::<Vec<_>>();
    let Some(operation) = arguments.get(2).map(String::as_str) else {
        return game_request_error(
            "game",
            "MISSING_OPERATION",
            "expected session, replay, capabilities, describe, entities, objectives, get, workspace-create, set, validate, diff, apply, apply-status, rollback, inspect, or preview",
        );
    };
    match operation {
        "session" if arguments.len() == 3 => crate::game_session::run(),
        "session" if arguments.len() == 5 && arguments[3] == "--game" =>
            crate::game_session::run_with_manifest(std::path::Path::new(&arguments[4])),
        "session" => game_request_error(
            operation,
            "UNEXPECTED_ARGUMENT",
            "session accepts JSONL on stdin and optional --game <manifest>",
        ),
        "capabilities" if arguments.len() == 3 => game_capabilities(),
        "replay" => crate::game_replay::run(&arguments[3..]),
        "describe" => game_describe(&arguments[3..]),
        "entities" => game_entities(&arguments[3..]),
        "objectives" => game_objectives(&arguments[3..]),
        "get" => game_get(&arguments[3..]),
        "workspace-create" | "set" | "validate" | "diff" | "apply" | "apply-status"
        | "rollback" | "inspect" | "preview" => {
            crate::game_authoring::run(operation, &arguments[3..])
        }
        "reset" => game_request_error(
            operation,
            "SESSION_CONTRACT_NOT_READY",
            "reset belongs to F4 session binding and is not implemented by definition transactions",
        ),
        "capabilities" => game_request_error(
            operation,
            "UNEXPECTED_ARGUMENT",
            "capabilities accepts no arguments",
        ),
        _ => game_request_error(
            operation,
            "UNKNOWN_OPERATION",
            "expected session, replay, capabilities, describe, entities, objectives, get, workspace-create, set, validate, diff, apply, apply-status, rollback, inspect, or preview",
        ),
    }
}

fn game_capabilities() -> ExitCode {
    let catalog = match default_catalog() {
        Ok(catalog) => catalog,
        Err(error) => return game_domain_error("capabilities", &error),
    };
    let registry = match engine_capabilities() {
        Ok(registry) => registry,
        Err(error) => return game_domain_error("capabilities", &error),
    };
    let data = serde_json::json!({
        "catalog_hash": catalog.catalog_hash(),
        "read_only": catalog.descriptors().all(|descriptor| descriptor.access.as_str() == "read_only"),
        "authoring_transaction_available": true,
        "authoring": {
            "change_set_schema": CHANGE_SET_SCHEMA,
            "game_definition_schema": GAME_DEFINITION_SCHEMA,
            "operation_schema": DefinitionOperation::schema_json(),
        },
        "writable_descriptor_count": catalog.descriptors().filter(|descriptor| descriptor.access.as_str() == "writable").count(),
        "limits": {"default_page_size": 100, "maximum_page_size": 100},
        "operations": {
            "session": crate::game_session::capabilities(),
            "replay": crate::game_replay::capabilities(),
            "capabilities": {"mutation": "none"},
            "describe": {"mutation": "none", "arguments": ["definition_source", "id", "limit", "cursor"]},
            "entities": {"mutation": "none", "arguments": ["definition_source", "id", "limit", "cursor"]},
            "objectives": {"mutation": "none", "arguments": ["definition_source", "id", "limit", "cursor"]},
            "get": {"mutation": "none", "arguments": ["definition_source", "id"]},
            "workspace-create": {"mutation": "create_workspace"},
            "set": {"mutation": "stage_only"},
            "validate": {"mutation": "none"},
            "diff": {"mutation": "none"},
            "apply": {"mutation": "atomic_commit"},
            "apply-status": {"mutation": "none"},
            "rollback": {"mutation": "atomic_commit"},
            "inspect": {"mutation": "none"},
            "preview": {"mutation": "none"}
        },
        "compiled_capabilities": registry.iter().map(|capability| capability.to_json()).collect::<Vec<_>>(),
        "semantic_ids": catalog.descriptors().map(|descriptor| descriptor.id.as_str()).collect::<Vec<_>>(),
    });
    game_success("capabilities", catalog.catalog_hash(), data, None)
}

fn game_entities(arguments: &[String]) -> ExitCode {
    let request = match parse_definition_request(arguments, false) {
        Ok(request) => request,
        Err((code, message)) => return game_request_error("entities", code, &message),
    };
    let catalog = match default_catalog() {
        Ok(catalog) => catalog,
        Err(error) => return game_domain_error("entities", &error),
    };
    let definition = match load_definition(request.source, &catalog) {
        Ok(definition) => definition,
        Err(error) => return game_domain_error("entities", &error),
    };
    let Some(level) = definition.level_definition() else {
        return game_request_error(
            "entities",
            "NO_LEVEL_DEFINITION",
            "definition contains no semantic level entities",
        );
    };
    let entities = if let Some(id) = request.id {
        let Ok(id) = sim_core::level_definition::LevelEntityId::parse(id.as_str()) else {
            return game_unknown_id("entities", id.as_str());
        };
        let Some(entity) = level.entity(&id) else {
            return game_unknown_id("entities", id.as_str());
        };
        vec![public_level_entity_json(entity)]
    } else {
        level
            .entities()
            .iter()
            .map(public_level_entity_json)
            .collect()
    };
    let offset = match parse_cursor(
        request.cursor.as_deref(),
        catalog.catalog_hash(),
        definition.definition_hash(),
    ) {
        Ok(offset) => offset,
        Err(message) => return game_request_error("entities", "INVALID_CURSOR", &message),
    };
    let total = entities.len();
    if offset > total {
        return game_request_error(
            "entities",
            "INVALID_CURSOR",
            "cursor offset exceeds result set",
        );
    }
    let end = offset.saturating_add(request.limit).min(total);
    let entities = entities[offset..end].to_vec();
    let next_cursor = (end < total).then(|| {
        format!(
            "v1.{}.{}.{}",
            catalog.catalog_hash().trim_start_matches("sha256:"),
            definition.definition_hash().trim_start_matches("sha256:"),
            end
        )
    });
    let mut data = serde_json::json!({
        "entities": entities,
        "page": {
            "total": total,
            "limit": request.limit,
            "next_cursor": next_cursor,
            "complete": end == total,
        },
    });
    match definition.authored_classes() {
        Ok(Some(classes)) => data["classes"] = serde_json::json!(classes),
        Ok(None) => {}
        Err(error) => return game_domain_error("entities", &error),
    }
    game_success(
        "entities",
        definition.definition_hash(),
        data,
        Some(&definition),
    )
}

fn game_objectives(arguments: &[String]) -> ExitCode {
    let request = match parse_definition_request(arguments, false) {
        Ok(request) => request,
        Err((code, message)) => return game_request_error("objectives", code, &message),
    };
    let catalog = match default_catalog() {
        Ok(catalog) => catalog,
        Err(error) => return game_domain_error("objectives", &error),
    };
    let definition = match load_definition(request.source, &catalog) {
        Ok(definition) => definition,
        Err(error) => return game_domain_error("objectives", &error),
    };
    let Some(level) = definition.level_definition() else {
        return game_request_error(
            "objectives",
            "NO_LEVEL_DEFINITION",
            "definition contains no semantic level objectives",
        );
    };
    let objectives = if let Some(id) = request.id {
        let Ok(id) = sim_core::level_definition::LevelObjectiveId::parse(id.as_str()) else {
            return game_unknown_id("objectives", id.as_str());
        };
        let Some(objective) = level.objective(&id) else {
            return game_unknown_id("objectives", id.as_str());
        };
        vec![public_level_objective_json(objective)]
    } else {
        level
            .objectives()
            .iter()
            .map(public_level_objective_json)
            .collect()
    };
    let offset = match parse_cursor(
        request.cursor.as_deref(),
        catalog.catalog_hash(),
        definition.definition_hash(),
    ) {
        Ok(offset) => offset,
        Err(message) => return game_request_error("objectives", "INVALID_CURSOR", &message),
    };
    let total = objectives.len();
    if offset > total {
        return game_request_error(
            "objectives",
            "INVALID_CURSOR",
            "cursor offset exceeds result set",
        );
    }
    let end = offset.saturating_add(request.limit).min(total);
    let objectives = objectives[offset..end].to_vec();
    let next_cursor = (end < total).then(|| {
        format!(
            "v1.{}.{}.{}",
            catalog.catalog_hash().trim_start_matches("sha256:"),
            definition.definition_hash().trim_start_matches("sha256:"),
            end
        )
    });
    game_success(
        "objectives",
        definition.definition_hash(),
        serde_json::json!({
            "objectives": objectives,
            "page": {
                "total": total,
                "limit": request.limit,
                "next_cursor": next_cursor,
                "complete": end == total,
            },
        }),
        Some(&definition),
    )
}

fn goat_placement_descriptor(definition: &GameDefinition, id: &SemanticId) -> Option<serde_json::Value> {
    let name = id.as_str().strip_suffix(".goat_properties")?;
    let entity = sim_core::level_definition::LevelEntityId::parse(name).ok()?;
    let row = definition.level_definition()?.entity(&entity)?;
    if row.kind() != sim_core::level_definition::LevelEntityKind::Creature(sim_core::level_definition::CreatureKind::Goat) {
        return None;
    }
    let placement_writable = row.creature_health().is_some_and(|health| {
        health.max_life_access() == sim_core::level_definition::LevelEntityParameterAccess::SessionReset
    });
    let supported = definition.authored_world_edits().is_some()
        || definition.required_capabilities().iter().any(|capability| {
            capability.id.as_str() == sim_core::game_definition::GOAT_MAX_LIFE_CAPABILITY_ID
                && capability.exact_version == 1
        });
    let access = if placement_writable && supported { "writable" } else { "read_only" };
    let value = definition.semantic_target_value(id)?;
    Some(serde_json::json!({
        "id": id, "kind": "entity_parameter", "access": access,
        "mutation_timing": "session_reset", "effective_value": value.to_json(),
        "fields": {
            "perception_radius": {"minimum":1, "maximum":65535, "unit":"world_units"},
            "decision_cadence": {"minimum":1, "maximum":256, "unit":"source_visits"},
            "speed": {"minimum":1, "maximum":32767, "unit":"source_speed"},
            "max_life": {"minimum":1, "maximum":2147483647, "unit":"life"}
        },
        "precedence": "Placement values override the assigned class and the active family policy. Unspecified fields inherit their defaults."
    }))
}

fn authored_flow_descriptor(definition: &GameDefinition, id: &SemanticId) -> Option<serde_json::Value> {
    if id.as_str() != "world.flow" || definition.authored_world_edits().is_none() {
        return None;
    }
    Some(serde_json::json!({
        "id": id, "kind": "runtime_flow", "mutation_timing": "session_reset",
        "access": "writable", "effective_value": definition.semantic_target_value(id)?.to_json()
    }))
}

fn creature_class_descriptor(definition: &GameDefinition, id: &SemanticId) -> Option<serde_json::Value> {
    let classes = definition.authored_classes().ok()?.unwrap_or_default();
    let value = if let Some(name) = id.as_str().strip_prefix("world.classes.") {
        serde_json::to_value(classes.variants.get(&SemanticId::parse(name).ok()?)?).ok()?
    } else {
        let name = sim_core::level_definition::LevelEntityId::parse(
            id.as_str().strip_suffix(".assigned_class")?,
        )
        .ok()?;
        serde_json::to_value(classes.placements.get(&name)).ok()?
    };
    creature_class_descriptor_with_value(definition, id, value)
}

fn creature_class_descriptor_with_value(
    definition: &GameDefinition,
    id: &SemanticId,
    value: serde_json::Value,
) -> Option<serde_json::Value> {
    use sim_core::level_definition::{CreatureKind, LevelEntityKind, LevelEntityParameterAccess};

    let kind = if id.as_str().starts_with("world.classes.") {
        "creature_class"
    } else {
        let name = id.as_str().strip_suffix(".assigned_class")?;
        let name = sim_core::level_definition::LevelEntityId::parse(name).ok()?;
        let row = definition.level_definition()?.entity(&name)?;
        let LevelEntityKind::Creature(family) = row.kind() else {
            return None;
        };
        let editable_health = row.creature_health().is_some_and(|health| {
            health.max_life_access() == LevelEntityParameterAccess::SessionReset
        });
        if !editable_health
            || !matches!(
                family,
                CreatureKind::Goat
                    | CreatureKind::Bee
                    | CreatureKind::Archer
                    | CreatureKind::Skeleton
                    | CreatureKind::Firefly
                    | CreatureKind::Dragon
            )
        {
            return None;
        }
        if definition.authored_world_edits().is_none()
            && !sim_core::game_definition::creature_max_life_capability_id(family).is_some_and(|id| {
                definition
                    .required_capabilities()
                    .iter()
                    .any(|cap| cap.id.as_str() == id && cap.exact_version == 1)
            })
        {
            return None;
        }
        "class_assignment"
    };
    Some(serde_json::json!({
        "id": id, "kind": kind, "mutation_timing": "session_reset",
        "effective_value": {"type": "structured", "value": value}
    }))
}

fn terrain_edit_descriptor(definition: &GameDefinition, id: &SemanticId) -> Option<serde_json::Value> {
    if definition.package_id() != "mc2.campaign"
        || !(id.as_str() == "world.player.start" || id.as_str().starts_with("world.terrain.x_"))
    {
        return None;
    }
    let value = definition.semantic_target_value(id)?;
    Some(serde_json::json!({
        "id": id, "kind": "hosted_terrain", "mutation_timing": "session_reset",
        "access": "writable_on_qualified_day_workspace", "effective_value": value.to_json()
    }))
}

fn authored_slot_descriptor(
    definition: &GameDefinition,
    id: &SemanticId,
) -> Option<serde_json::Value> {
    let class_sprite = definition.supports_mc2_creature_class_sprite_slot(id);
    let terrain_texture = id.as_str().starts_with("presentation.terrain.material_");
    let binding = definition.authored_asset_binding(id).or_else(|| {
        definition.mc2_asset_import_binding(id).filter(|binding| {
            binding.effective_artifact_id.is_some() || class_sprite || terrain_texture || id.as_str() == "audio.spell.fireball.launch"
        })
    })?;
    let mut descriptor = serde_json::json!({
        "id": id,
        "kind": "asset_slot",
        "artifact_kind": binding.artifact_kind,
        "effective_artifact_id": binding.effective_artifact_id,
        "access": "writable",
        "mutation_timing": "session_reset"
    });
    if terrain_texture {
        descriptor["terrain_tile"] = serde_json::json!({"width":32,"height":32,"frames":1,"alpha":"opaque"});
    }
    if class_sprite {
        descriptor["supported_layouts"] = serde_json::json!({
            "goat": {"directions": 3, "frames_per_direction": 5},
            "bee": {"directions": 8, "frames_per_direction": 1},
            "archer": {"frames": 1}, "skeleton": {"frames": 1},
            "firefly": {"frames": 1}, "dragon": {"frames": 1},
            "alpha": "binary"
        });
    }
    Some(descriptor)
}

fn game_describe(arguments: &[String]) -> ExitCode {
    let request = match parse_definition_request(arguments, false) {
        Ok(request) => request,
        Err((code, message)) => return game_request_error("describe", code, &message),
    };
    let catalog = match default_catalog() {
        Ok(catalog) => catalog,
        Err(error) => return game_domain_error("describe", &error),
    };
    let definition = match load_definition(request.source, &catalog) {
        Ok(definition) => definition,
        Err(error) => return game_domain_error("describe", &error),
    };
    let descriptors = match request.id {
        Some(id) => {
            if let Some(descriptor) = goat_placement_descriptor(&definition, &id)
                .or_else(|| creature_class_descriptor(&definition, &id))
                .or_else(|| authored_flow_descriptor(&definition, &id))
                .or_else(|| terrain_edit_descriptor(&definition, &id)) {
                vec![descriptor]
            } else if let Some(descriptor) = authored_slot_descriptor(&definition, &id) {
                vec![descriptor]
            } else if let Some(descriptor) = definition.semantic_descriptor(&catalog, &id) {
                vec![public_semantic_descriptor_json(
                    &definition,
                    &descriptor,
                    definition.value(&id),
                )]
            } else if let Some(descriptor) = definition.level_entity_position_descriptor(&id) {
                let effective = definition.semantic_target_value(&id);
                vec![descriptor.to_json(effective.as_ref())]
            } else if let Some(descriptor) = definition.level_countdown_arming_ticks_descriptor(&id)
            {
                let effective = definition.semantic_target_value(&id);
                vec![descriptor.to_json(effective.as_ref())]
            } else if let Some(descriptor) = definition.level_creature_max_life_descriptor(&id) {
                let effective = definition.semantic_target_value(&id);
                vec![descriptor.to_json(effective.as_ref())]
            } else if let Some(descriptor) =
                definition.level_house_construction_visits_descriptor(&id)
            {
                let effective = definition.semantic_target_value(&id);
                vec![descriptor.to_json(effective.as_ref())]
            } else if let Some(descriptor) = definition.level_switch_overlap_extent_descriptor(&id)
            {
                let effective = definition.semantic_target_value(&id);
                vec![descriptor.to_json(effective.as_ref())]
            } else if let Some(descriptor) =
                definition.level_experience_scroll_award_descriptor(&id)
            {
                let effective = definition.semantic_target_value(&id);
                vec![descriptor.to_json(effective.as_ref())]
            } else if let Some(descriptor) = definition.level_objective_condition_descriptor(&id) {
                let effective = definition.semantic_target_value(&id);
                vec![descriptor.to_json(effective.as_ref())]
            } else {
                return game_unknown_id("describe", id.as_str());
            }
        }
        None => {
            let mut descriptors = definition
                .semantic_descriptors(&catalog)
                .into_iter()
                .map(|descriptor| {
                    public_semantic_descriptor_json(
                        &definition,
                        &descriptor,
                        definition.value(&descriptor.id),
                    )
                })
                .collect::<Vec<_>>();
            let launch_slot = SemanticId::parse("audio.spell.fireball.launch")
                .expect("static Fireball launch slot");
            if definition.mc2_asset_import_binding(&launch_slot).is_some()
                && let Some(descriptor) = authored_slot_descriptor(&definition, &launch_slot)
            {
                descriptors.push(descriptor);
            }
            descriptors.extend(
                definition
                    .level_entity_position_descriptors()
                    .into_iter()
                    .map(|descriptor| {
                        let effective = definition.semantic_target_value(&descriptor.id);
                        descriptor.to_json(effective.as_ref())
                    }),
            );
            descriptors.extend(
                definition
                    .level_countdown_arming_ticks_descriptors()
                    .into_iter()
                    .map(|descriptor| {
                        let effective = definition.semantic_target_value(&descriptor.id);
                        descriptor.to_json(effective.as_ref())
                    }),
            );
            descriptors.extend(
                definition
                    .level_creature_max_life_descriptors()
                    .into_iter()
                    .map(|descriptor| {
                        let effective = definition.semantic_target_value(&descriptor.id);
                        descriptor.to_json(effective.as_ref())
                    }),
            );
            descriptors.extend(
                definition
                    .level_house_construction_visits_descriptors()
                    .into_iter()
                    .map(|descriptor| {
                        let effective = definition.semantic_target_value(&descriptor.id);
                        descriptor.to_json(effective.as_ref())
                    }),
            );
            descriptors.extend(
                definition
                    .level_switch_overlap_extent_descriptors()
                    .into_iter()
                    .map(|descriptor| {
                        let effective = definition.semantic_target_value(&descriptor.id);
                        descriptor.to_json(effective.as_ref())
                    }),
            );
            descriptors.extend(
                definition
                    .level_experience_scroll_award_descriptors()
                    .into_iter()
                    .map(|descriptor| {
                        let effective = definition.semantic_target_value(&descriptor.id);
                        descriptor.to_json(effective.as_ref())
                    }),
            );
            descriptors.extend(
                definition
                    .level_objective_condition_descriptors()
                    .into_iter()
                    .map(|descriptor| {
                        let effective = definition.semantic_target_value(&descriptor.id);
                        descriptor.to_json(effective.as_ref())
                    }),
            );
            if let Ok(id) = SemanticId::parse("world.flow")
                && let Some(descriptor) = authored_flow_descriptor(&definition, &id)
            {
                descriptors.push(descriptor);
            }
            if let Some(level) = definition.level_definition() {
                if let Ok(classes) = definition.authored_classes() {
                    let classes = classes.unwrap_or_default();
                    for (name, class) in &classes.variants {
                        if let Ok(id) = SemanticId::parse(&format!("world.classes.{}", name.as_str()))
                            && let Ok(value) = serde_json::to_value(class)
                            && let Some(descriptor) = creature_class_descriptor_with_value(&definition, &id, value) {
                            descriptors.push(descriptor);
                        }
                    }
                    let slots: std::collections::BTreeSet<_> =
                        classes.variants.values().filter_map(|class| class.sprite()).collect();
                    descriptors.extend(slots.into_iter().filter_map(|slot| authored_slot_descriptor(&definition, slot)));
                    for row in level.entities() {
                        if let Ok(id) = SemanticId::parse(&format!("{}.assigned_class", row.id().as_str()))
                            && let Ok(value) = serde_json::to_value(classes.placements.get(row.id()))
                            && let Some(descriptor) = creature_class_descriptor_with_value(&definition, &id, value) {
                            descriptors.push(descriptor);
                        }
                    }
                }
                for row in level.entities().iter().filter(|row| matches!(row.kind(),
                    sim_core::level_definition::LevelEntityKind::Creature(sim_core::level_definition::CreatureKind::Goat))) {
                    if let Ok(id) = SemanticId::parse(&format!("{}.goat_properties", row.id().as_str()))
                        && let Some(descriptor) = goat_placement_descriptor(&definition, &id)
                    {
                        descriptors.push(descriptor);
                    }
                }
            }
            descriptors
        }
    };
    let offset = match parse_cursor(
        request.cursor.as_deref(),
        catalog.catalog_hash(),
        definition.definition_hash(),
    ) {
        Ok(offset) => offset,
        Err(message) => return game_request_error("describe", "INVALID_CURSOR", &message),
    };
    let total = descriptors.len();
    if offset > total {
        return game_request_error(
            "describe",
            "INVALID_CURSOR",
            "cursor offset exceeds result set",
        );
    }
    let end = offset.saturating_add(request.limit).min(total);
    let descriptors = descriptors[offset..end].to_vec();
    let next_cursor = (end < total).then(|| {
        format!(
            "v1.{}.{}.{}",
            catalog.catalog_hash().trim_start_matches("sha256:"),
            definition.definition_hash().trim_start_matches("sha256:"),
            end
        )
    });
    let data = serde_json::json!({
        "catalog_hash": catalog.catalog_hash(),
        "descriptors": descriptors,
        "page": {
            "total": total,
            "limit": request.limit,
            "next_cursor": next_cursor,
            "complete": end == total,
        },
    });
    game_success(
        "describe",
        definition.definition_hash(),
        data,
        Some(&definition),
    )
}

fn game_get(arguments: &[String]) -> ExitCode {
    let request = match parse_definition_request(arguments, true) {
        Ok(request) => request,
        Err((code, message)) => return game_request_error("get", code, &message),
    };
    let catalog = match default_catalog() {
        Ok(catalog) => catalog,
        Err(error) => return game_domain_error("get", &error),
    };
    let definition = match load_definition(request.source, &catalog) {
        Ok(definition) => definition,
        Err(error) => return game_domain_error("get", &error),
    };
    let id = request.id.expect("get request parser requires an ID");
    if let Some(descriptor) = goat_placement_descriptor(&definition, &id)
                .or_else(|| creature_class_descriptor(&definition, &id))
                .or_else(|| authored_flow_descriptor(&definition, &id))
                .or_else(|| terrain_edit_descriptor(&definition, &id)) {
        let data = serde_json::json!({"value": descriptor["effective_value"], "descriptor": descriptor});
        return game_success("get", definition.definition_hash(), data, Some(&definition));
    }
    if let Some(descriptor) = authored_slot_descriptor(&definition, &id) {
        let data = serde_json::json!({
            "value": {"type": "reference", "value": descriptor["effective_artifact_id"]},
            "descriptor": descriptor
        });
        return game_success("get", definition.definition_hash(), data, Some(&definition));
    }
    let Some(descriptor) = definition.semantic_descriptor(&catalog, &id) else {
        if let Some(descriptor) = definition.level_entity_position_descriptor(&id) {
            let value = definition
                .semantic_target_value(&id)
                .expect("position descriptor has semantic readback");
            return game_success(
                "get",
                definition.definition_hash(),
                serde_json::json!({
                    "descriptor": descriptor.to_json(Some(&value)),
                    "value": value.to_json(),
                }),
                Some(&definition),
            );
        }
        if let Some(descriptor) = definition.level_objective_condition_descriptor(&id) {
            let value = definition
                .semantic_target_value(&id)
                .expect("objective descriptor has semantic readback");
            return game_success(
                "get",
                definition.definition_hash(),
                serde_json::json!({
                    "descriptor": descriptor.to_json(Some(&value)),
                    "value": value.to_json(),
                }),
                Some(&definition),
            );
        }
        if let Some(descriptor) = definition.level_countdown_arming_ticks_descriptor(&id) {
            let value = definition
                .semantic_target_value(&id)
                .expect("countdown descriptor has semantic readback");
            return game_success(
                "get",
                definition.definition_hash(),
                serde_json::json!({
                    "descriptor": descriptor.to_json(Some(&value)),
                    "value": value.to_json(),
                }),
                Some(&definition),
            );
        }
        if let Some(descriptor) = definition.level_creature_max_life_descriptor(&id) {
            let value = definition
                .semantic_target_value(&id)
                .expect("creature-health descriptor has semantic readback");
            return game_success(
                "get",
                definition.definition_hash(),
                serde_json::json!({
                    "descriptor": descriptor.to_json(Some(&value)),
                    "value": value.to_json(),
                }),
                Some(&definition),
            );
        }
        if let Some(descriptor) = definition.level_house_construction_visits_descriptor(&id) {
            let value = definition
                .semantic_target_value(&id)
                .expect("grouped House construction descriptor has semantic readback");
            return game_success(
                "get",
                definition.definition_hash(),
                serde_json::json!({
                    "descriptor": descriptor.to_json(Some(&value)),
                    "value": value.to_json(),
                }),
                Some(&definition),
            );
        }
        if let Some(descriptor) = definition.level_switch_overlap_extent_descriptor(&id) {
            let value = definition
                .semantic_target_value(&id)
                .expect("switch-overlap descriptor has semantic readback");
            return game_success(
                "get",
                definition.definition_hash(),
                serde_json::json!({
                    "descriptor": descriptor.to_json(Some(&value)),
                    "value": value.to_json(),
                }),
                Some(&definition),
            );
        }
        if let Some(descriptor) = definition.level_experience_scroll_award_descriptor(&id) {
            let value = definition
                .semantic_target_value(&id)
                .expect("Experience Scroll descriptor has semantic readback");
            return game_success(
                "get",
                definition.definition_hash(),
                serde_json::json!({
                    "descriptor": descriptor.to_json(Some(&value)),
                    "value": value.to_json(),
                }),
                Some(&definition),
            );
        }
        let entity = sim_core::level_definition::LevelEntityId::parse(id.as_str())
            .ok()
            .and_then(|entity_id| {
                definition
                    .level_definition()
                    .and_then(|level| level.entity(&entity_id))
            });
        let Some(entity) = entity else {
            return game_unknown_id("get", id.as_str());
        };
        return game_success(
            "get",
            definition.definition_hash(),
            serde_json::json!({"entity": public_level_entity_json(entity)}),
            Some(&definition),
        );
    };
    let value = if catalog.descriptor(&id).is_none() {
        match definition.semantic_target_value(&id) {
            Some(value) => value,
            None => return game_unknown_id("get", id.as_str()),
        }
    } else {
        match catalog.read(&definition, &id) {
            Ok(value) => value,
            Err(error) => return game_domain_error("get", &error),
        }
    };
    let data = serde_json::json!({
        "descriptor": public_semantic_descriptor_json(&definition, &descriptor, Some(&value)),
        "value": value.to_json(),
    });
    game_success("get", definition.definition_hash(), data, Some(&definition))
}

fn public_semantic_descriptor_json(
    definition: &GameDefinition,
    descriptor: &SemanticDescriptor,
    effective_value: Option<&SemanticValue>,
) -> serde_json::Value {
    if !matches!(
        descriptor.id.as_str(),
        "presentation.spell.fireball.projectile_asset"
            | sim_core::game_definition::FIREBALL_LAUNCH_SOUND_ASSET_SLOT_ID
    ) {
        return descriptor.to_json(effective_value);
    }
    let compatible = definition
        .compatible_presentation_artifacts(&descriptor.id)
        .unwrap_or_default();
    let installed_artifact_id = effective_value.and_then(|effective| {
        let SemanticValue::Reference(reference) = effective else {
            return None;
        };
        compatible
            .iter()
            .find(|artifact| artifact.content_address == *reference)
            .map(|artifact| artifact.artifact_id.clone())
    });
    let retained_binding = definition.mc2_asset_import_binding(&descriptor.id);
    let retained_artifact_id = retained_binding.as_ref()
        .and_then(|binding| binding.effective_artifact_id.as_ref());
    let retained_value = retained_artifact_id
        .and_then(|id| SemanticId::parse(&format!("world.import.{}", id.as_str())).ok())
        .and_then(|id| match definition.semantic_target_value(&id)? {
            SemanticValue::Structured(serde_json::Value::String(address)) => {
                Some(SemanticValue::Reference(address))
            }
            _ => None,
        });
    let effective_artifact_id = retained_artifact_id
        .map(|id| id.as_str().to_owned())
        .or(installed_artifact_id);
    let mut value = descriptor.to_json(retained_value.as_ref().or(effective_value));
    let object = value
        .as_object_mut()
        .expect("semantic descriptor JSON is an object");
    object.insert(
        "effective_artifact_id".to_owned(),
        serde_json::to_value(effective_artifact_id)
            .expect("optional artifact identifier is serializable"),
    );
    object.insert(
        "compatible_artifacts".to_owned(),
        serde_json::to_value(compatible).expect("compatible artifact rows are serializable"),
    );
    if let Some(binding) = retained_binding {
        object.insert("retained_import_binding".to_owned(), serde_json::json!(binding));
    }
    value
}

fn public_level_entity_json(
    entity: &sim_core::level_definition::LevelEntityDefinition,
) -> serde_json::Value {
    serde_json::json!({
        "id": entity.id(),
        "kind": entity.kind(),
        "position": entity.position(),
        "position_access": entity.position_access(),
        "switch_overlap": entity.switch_overlap(),
        "creature_health": entity.creature_health(),
        "experience_scroll": entity.experience_scroll(),
    })
}

fn public_level_objective_json(
    objective: &sim_core::level_definition::LevelObjectiveDefinition,
) -> serde_json::Value {
    serde_json::json!({
        "id": objective.id(),
        "condition": objective.condition(),
        "condition_access": objective.condition_access(),
    })
}

fn parse_definition_request(
    arguments: &[String],
    require_id: bool,
) -> Result<DefinitionRequest, (&'static str, String)> {
    let mut package = None;
    let mut campaign_package = None;
    let mut workspace = None;
    let mut owner_export = None;
    let mut owner_closure = None;
    let mut owner_cache = None;
    let mut id = None;
    let mut limit = 100_usize;
    let mut cursor = None;
    let mut index = 0;
    while index < arguments.len() {
        let flag = arguments[index].as_str();
        let Some(value) = arguments.get(index + 1) else {
            return Err(("MISSING_VALUE", format!("{flag} requires a value")));
        };
        let target = match flag {
            "--package" => &mut package,
            "--campaign-package" => &mut campaign_package,
            "--workspace" => &mut workspace,
            "--owner-export" => &mut owner_export,
            "--owner-closure" => &mut owner_closure,
            "--owner-cache" => &mut owner_cache,
            "--id" => {
                if id.is_some() {
                    return Err((
                        "DUPLICATE_ARGUMENT",
                        "--id appears more than once".to_owned(),
                    ));
                }
                id = Some(
                    SemanticId::parse(value)
                        .map_err(|error| ("INVALID_SEMANTIC_ID", error.message))?,
                );
                index += 2;
                continue;
            }
            "--limit" => {
                limit = value
                    .parse::<usize>()
                    .ok()
                    .filter(|value| (1..=100).contains(value))
                    .ok_or_else(|| {
                        (
                            "INVALID_LIMIT",
                            "--limit must be an integer from 1 through 100".to_owned(),
                        )
                    })?;
                index += 2;
                continue;
            }
            "--cursor" => {
                if cursor.replace(value.clone()).is_some() {
                    return Err((
                        "DUPLICATE_ARGUMENT",
                        "--cursor appears more than once".to_owned(),
                    ));
                }
                index += 2;
                continue;
            }
            _ => {
                return Err((
                    "UNKNOWN_ARGUMENT",
                    format!("unknown game-contract argument: {flag}"),
                ));
            }
        };
        if target.is_some() {
            return Err((
                "DUPLICATE_ARGUMENT",
                format!("{flag} appears more than once"),
            ));
        }
        *target = Some(std::path::PathBuf::from(value));
        index += 2;
    }
    if require_id && id.is_none() {
        return Err(("MISSING_ID", "get requires --id <semantic-id>".to_owned()));
    }
    let source = match (
        workspace,
        package,
        campaign_package,
        owner_export,
        owner_closure,
        owner_cache,
    ) {
        (Some(path), None, None, None, None, None) => DefinitionSource::Workspace(path),
        (None, Some(path), None, None, None, None) => DefinitionSource::Portable(path),
        (None, None, Some(package), None, None, owner_cache) => DefinitionSource::Campaign {
            package,
            owner_cache,
        },
        (None, None, None, Some(export), Some(closure), Some(cache)) => {
            DefinitionSource::Owner(Mc2OwnedInputs::new(export, closure, cache))
        }
        (None, None, None, None, None, None) => {
            return Err((
                "MISSING_DEFINITION_SOURCE",
                "provide --workspace, --package, --campaign-package, or all three --owner-export/--owner-closure/--owner-cache paths"
                    .to_owned(),
            ));
        }
        _ => {
            return Err((
                "AMBIGUOUS_DEFINITION_SOURCE",
                "workspace, portable, campaign, and owner inputs are mutually exclusive; owner input requires all three paths"
                    .to_owned(),
            ));
        }
    };
    if require_id && cursor.is_some() {
        return Err((
            "UNEXPECTED_ARGUMENT",
            "get does not accept --cursor".to_owned(),
        ));
    }
    Ok(DefinitionRequest {
        source,
        id,
        limit,
        cursor,
    })
}

fn parse_cursor(
    cursor: Option<&str>,
    catalog_hash: &str,
    definition_hash: &str,
) -> Result<usize, String> {
    let Some(cursor) = cursor else {
        return Ok(0);
    };
    let parts = cursor.split('.').collect::<Vec<_>>();
    if parts.len() != 4
        || parts[0] != "v1"
        || parts[1] != catalog_hash.trim_start_matches("sha256:")
        || parts[2] != definition_hash.trim_start_matches("sha256:")
    {
        return Err("cursor is malformed or belongs to a different catalog/definition".to_owned());
    }
    parts[3]
        .parse::<usize>()
        .map_err(|_| "cursor offset is malformed".to_owned())
}

pub(crate) fn load_definition(
    source: DefinitionSource,
    catalog: &SemanticCatalog,
) -> sim_core::game_definition::Result<GameDefinition> {
    match source {
        DefinitionSource::Portable(path) => {
            let capabilities = engine_capabilities()?;
            if sim_core::authored_world::has_authored_manifest(&path) {
                return Ok(sim_core::game_definition::AuthoredWorldPackage::load(
                    &path, &capabilities, catalog,
                )?.definition);
            }
            GameDefinition::from_package(GamePackage::load(path)?, &capabilities, catalog)
        }
        DefinitionSource::Campaign {
            package,
            owner_cache,
        } => match owner_cache {
            Some(owner_cache) => sim_core::campaign::backend::load_mc2_campaign_with_owner_cache(
                package,
                owner_cache,
                catalog,
            ),
            None => sim_core::campaign::backend::load_mc2_campaign(package, catalog),
        },
        DefinitionSource::Owner(inputs) => load_mc2_owned(&inputs, catalog),
        DefinitionSource::Workspace(path) => sim_core::game_definition::WorkspaceStore::open(path)
            .active_definition()
            .map_err(|error| DefinitionError {
                code: sim_core::game_definition::DefinitionErrorCode::Io,
                path_or_id: error.path_or_id,
                message: error.message,
            }),
    }
}

fn definition_identity(definition: &GameDefinition) -> serde_json::Value {
    serde_json::json!({
        "schema": definition.schema(),
        "revision": definition.revision(),
        "definition_hash": definition.definition_hash(),
        "package_id": definition.package_id(),
        "package_version": definition.package_version(),
        "package_graph_hash": definition.package_graph_hash(),
        "artifact_graph_hash": definition.artifact_graph_hash(),
        "provenance": {
            "kind": definition.provenance().kind.as_str(),
            "distribution": definition.provenance().distribution,
            "source_sha256": definition.provenance().source_sha256,
        },
    })
}

pub(crate) fn game_success(
    operation: &str,
    request_identity: &str,
    data: serde_json::Value,
    definition: Option<&GameDefinition>,
) -> ExitCode {
    game_result(operation, request_identity, data, definition, ExitCode::SUCCESS)
}

pub(crate) fn game_result(
    operation: &str,
    request_identity: &str,
    data: serde_json::Value,
    definition: Option<&GameDefinition>,
    exit: ExitCode,
) -> ExitCode {
    let identity = definition.map_or_else(
        || {
            serde_json::json!({
                "package_graph_hash": null,
                "definition_hash": null,
                "session_id": null,
                "generation": null,
                "tick": null,
            })
        },
        definition_identity,
    );
    let value = serde_json::json!({
        "ok": exit == ExitCode::SUCCESS,
        "contract_version": sim_core::game_definition::SEMANTIC_CONTRACT_VERSION,
        "engine_version": env!("CARGO_PKG_VERSION"),
        "request_id": format!("{operation}:{}", request_identity.trim_start_matches("sha256:")),
        "operation": operation,
        "data": data,
        "identity": identity,
        "warnings": [],
        "errors": [],
        "recommended_operations": [],
    });
    println!(
        "{}",
        serde_json::to_string(&value).expect("game-contract output is serializable")
    );
    exit
}

pub(crate) fn game_domain_error(operation: &str, error: &DefinitionError) -> ExitCode {
    game_error(operation, error.to_json(operation));
    ExitCode::from(3)
}

fn game_unknown_id(operation: &str, id: &str) -> ExitCode {
    game_error(
        operation,
        serde_json::json!({
            "code": "UNKNOWN_ID",
            "message": "semantic ID is not present in the catalog",
            "path_or_id": id,
            "retryable": false,
            "state_changed": false,
            "safe_alternative": "game capabilities",
            "expected_identity": null,
            "actual_identity": null,
        }),
    );
    ExitCode::from(3)
}

pub(crate) fn game_request_error(operation: &str, code: &str, message: &str) -> ExitCode {
    game_error(
        operation,
        serde_json::json!({
            "code": code,
            "message": message,
            "path_or_id": null,
            "retryable": false,
            "state_changed": false,
            "remediation": "repair the request and retry the same read-only operation",
            "safe_alternative": "sim-cli game capabilities",
            "expected_identity": null,
            "actual_identity": null,
        }),
    );
    ExitCode::from(2)
}

pub(crate) fn game_error(operation: &str, error: serde_json::Value) {
    eprintln!(
        "{}",
        serde_json::json!({
            "ok": false,
            "contract_version": sim_core::game_definition::SEMANTIC_CONTRACT_VERSION,
            "engine_version": env!("CARGO_PKG_VERSION"),
            "request_id": format!("{operation}:rejected"),
            "operation": operation,
            "data": null,
            "identity": {
                "package_graph_hash": null,
                "definition_hash": null,
                "session_id": null,
                "generation": null,
                "tick": null,
            },
            "warnings": [],
            "errors": [error],
            "recommended_operations": ["capabilities"],
        })
    );
}
