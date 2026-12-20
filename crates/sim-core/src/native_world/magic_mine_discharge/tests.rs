use super::{SourceProduct, captured_profile, source_product};
use crate::Position;
use crate::world::fields::magic_mine::{CapturedSpell, ProjectileRequest};

fn mine_row(family: u16, tier: u16) -> super::EntitySnapshot {
    let mut mine = crate::world::terrain::cave_features::new_event(3, 1, Position::default());
    mine.class = 10;
    mine.model = 78;
    mine.record[58..60].copy_from_slice(&family.to_le_bytes());
    mine.record[56..58].copy_from_slice(&tier.to_le_bytes());
    mine
}

fn request(family: u8, tier: u8) -> ProjectileRequest {
    ProjectileRequest {
        owner_slot: 1,
        target_slot: 2,
        target_position: Position::default(),
        family,
        tier,
        damage: 100,
        yaw_offset: 0,
        altitude_offset: 0,
    }
}

fn captured(family: u8, tier: u8, life: u8) -> CapturedSpell {
    CapturedSpell {
        family,
        tier,
        damage: 100,
        font_type: 1,
        life,
    }
}

#[test]
fn captured_payload_constructors_publish_source_packets_and_reach_the_scheduler() {
    use crate::PlayerCommand;
    use crate::campaign::CampaignSession;
    use crate::campaign::spec::CampaignSelection;
    let package = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(
        "../../private/generated/all-spells-20261104-integration/current-owner-package/level18",
    );
    let base =
        CampaignSession::open(package, CampaignSelection::ordinary(18).unwrap()).unwrap();
    let owner = base.simulation().state.entity_index;
    let target = base
        .simulation()
        .entities()
        .iter()
        .find(|row| row.active && (row.class, row.model) == (3, 1) && row.life > 0)
        .expect("actual owner package has a rival wizard")
        .index;
    // The acquired Mine scenario owns real capture/target/release/damage
    // and cleanup. This declared captured-payload boundary control covers
    // every 6DCA0 constructor/tier without fabricating 33 player casts.
    for family in [0, 7, 9, 13, 15, 16, 17, 18, 20, 21, 25] {
        for tier in 0..3 {
            let mut campaign = base.clone();
            let origin = Position {
                x: 32_768,
                y: 32_768,
                z: 12_000,
            };
            let destination = Position {
                x: 32_768,
                y: 40_768,
                z: 11_000,
            };
            campaign
                .simulation_mut()
                .set_entity_position(target, destination)
                .unwrap();
            let (slot, generation, before_life) = {
                let particles = &campaign
                    .simulation()
                    .session
                    .definition
                    .presentation
                    .particles
                    .clone();
                let live = &mut campaign.simulation_mut().session.state.live;
                let mine = crate::world::fields::magic_mine::construct(
                    &mut live.arena,
                    &mut live.terrain,
                    origin,
                    particles[66],
                )
                .unwrap()
                .unwrap();
                let row = &mut live.arena.entities[usize::from(mine)];
                row.record[54..56].copy_from_slice(&owner.to_le_bytes());
                row.record[58..60].copy_from_slice(&u16::from(family).to_le_bytes());
                row.record[56..58].copy_from_slice(&u16::from(tier).to_le_bytes());
                row.set_source_word_96(target);
                row.set_source_byte_46(5);
                let captured = captured_profile(row, &Default::default()).unwrap().unwrap();
                let request = ProjectileRequest {
                    owner_slot: owner,
                    target_slot: target,
                    target_position: destination,
                    family,
                    tier,
                    damage: captured.damage,
                    yaw_offset: 0,
                    altitude_offset: row.array_yaw(),
                };
                let product = source_product(request, Some(captured)).unwrap().unwrap();
                let (slot, base_yaw) = super::construct_request(
                    &mut live.arena,
                    &mut live.terrain,
                    particles,
                    mine,
                    request,
                    Some(captured),
                )
                .unwrap()
                .unwrap();
                if family == 0 {
                    let shot = live
                        .arena
                        .objects
                        .fireball_projectiles()
                        .iter()
                        .find(|shot| shot.active && shot.source_entity_index == slot)
                        .unwrap();
                    assert_eq!(
                        (shot.source_model, shot.action),
                        if tier == 2 { (28, 29) } else { (0, 0) }
                    );
                    assert_eq!(
                        (
                            shot.target_class,
                            shot.target_model,
                            shot.source_subspell_index
                        ),
                        (255, 255, 100)
                    );
                    assert_eq!(shot.owner_entity_index, owner);
                } else {
                    let shot = &live.arena.entities[usize::from(slot)];
                    assert_eq!(shot.class, 9);
                    assert_eq!(
                        shot.record[71..73],
                        [
                            super::source_selector(product).0,
                            super::source_selector(product).1
                        ]
                    );
                    assert_eq!(shot.source_id, owner);
                    let damage = if family == 13 {
                        100
                    } else if matches!(family, 21 | 25) && captured.life != 0 {
                        captured.damage / u16::from(captured.life)
                    } else {
                        captured.damage
                    };
                    assert_eq!(shot.subspell_index, damage, "family{family}/tier{tier}");
                    if !matches!(family, 7 | 13) {
                        assert_eq!(shot.record[74], captured.life);
                    }
                    assert_eq!(shot.yaw, base_yaw);
                }
                // Fireball owns these mutable words in its typed carrier;
                // status_parent intentionally projects only status fields.
                let (roll, fov, link, life) = if family == 0 {
                    let shot = live
                        .arena
                        .objects
                        .fireball_projectiles()
                        .iter()
                        .find(|shot| shot.active && shot.source_entity_index == slot)
                        .unwrap();
                    (
                        shot.roll,
                        shot.fov,
                        shot.target_source_entity_index,
                        i32::from(shot.life),
                    )
                } else {
                    let row = &live.arena.entities[usize::from(slot)];
                    (row.source_roll(), row.fov, row.source_word_96(), row.life)
                };
                let target_row = &live.arena.entities[usize::from(target)];
                let target_centre = super::super::guided_projectile::centre(
                    target_row.position,
                    target_row.model,
                    target_row.array_yaw(),
                );
                let expected =
                    crate::combat::projectile::projectile_guidance_angles(origin, target_centre);
                assert_eq!(
                    (roll, fov),
                    expected,
                    "family{family}/tier{tier} current target-height aim"
                );
                assert_eq!(link, target);
                (slot, live.arena.objects.slot_generation(slot), life)
            };
            campaign.step(PlayerCommand::default(), 0);
            let simulation = campaign.simulation();
            assert!(
                !simulation.dispatch_events().iter().any(|event| matches!(
                    event,
                    crate::native_world::Mc2DispatchEvent::Error { .. }
                )),
                "family{family}/tier{tier}: {:?}",
                simulation.dispatch_events()
            );
            let arena = &simulation.session.state.live.arena;
            let consumed = if family == 0 {
                arena
                    .objects
                    .fireball_projectiles()
                    .iter()
                    .find(|shot| shot.source_entity_index == slot)
                    .is_none_or(|shot| {
                        !shot.active
                            || shot.drawing_disabled
                            || i32::from(shot.life) < before_life
                    })
            } else {
                let after = &simulation.entities()[usize::from(slot)];
                !after.active || after.drawing_disabled() || after.life < before_life
            };
            assert!(
                arena.objects.slot_generation(slot) != generation || consumed,
                "family{family}/tier{tier} must reach its ordinary callback"
            );
        }
    }
}

#[test]
fn source_dispatch_keeps_null_families_null_and_constructs_every_real_family() {
    assert_eq!(
        source_product(request(1, 0), Some(captured(1, 0, 0))),
        Ok(None)
    );
    assert_eq!(
        source_product(request(23, 0), Some(captured(23, 0, 0))),
        Ok(None)
    );
    assert_eq!(
        source_product(request(7, 0), Some(captured(7, 0, 3))),
        Ok(None)
    );
    for family in [9, 13, 15, 16, 17, 18, 20, 21, 25] {
        assert_eq!(
            source_product(request(family, 0), Some(captured(family, 0, 0))),
            Ok(Some(SourceProduct::Guided { family }))
        );
    }
    assert_eq!(
        source_product(request(0, 2), Some(captured(0, 2, 2))),
        Ok(Some(SourceProduct::Fireball { terminal_model: 76 }))
    );
    for family in [19, 22, 24] {
        assert_eq!(
            source_product(request(family, 0), Some(captured(family, 0, 0))),
            Ok(None)
        );
    }
    assert_eq!(
        source_product(request(7, 2), Some(captured(7, 2, 2))),
        Ok(Some(SourceProduct::LightningStormShot))
    );
    assert!(
        source_product(
            request(7, 2),
            Some(CapturedSpell {
                damage: 101,
                ..captured(7, 2, 2)
            })
        )
        .is_err()
    );
}

#[test]
fn captured_profile_resolves_owner_spell_rows_and_rejects_invalid_words() {
    let lightning = captured_profile(&mine_row(7, 2), &Default::default()).unwrap().unwrap();
    assert_eq!(
        lightning,
        CapturedSpell {
            family: 7,
            tier: 2,
            damage: 800,
            font_type: 0,
            life: 2,
        }
    );

    let source_owner_fireball = captured_profile(&mine_row(0, 2), &Default::default()).unwrap().unwrap();
    assert_eq!(source_owner_fireball.damage, 180);
    assert_eq!(source_owner_fireball.life, 2);

    let genuinely_null = captured_profile(&mine_row(23, 1), &Default::default()).unwrap().unwrap();
    assert_eq!(genuinely_null.damage, 5_000);
    let mut null_request = request(23, 1);
    null_request.damage = genuinely_null.damage;
    assert_eq!(source_product(null_request, Some(genuinely_null)), Ok(None));

    let meteor = captured_profile(&mine_row(9, 0), &Default::default()).unwrap().unwrap();
    let mut meteor_request = request(9, 0);
    meteor_request.damage = meteor.damage;
    assert_eq!(
        source_product(meteor_request, Some(meteor)),
        Ok(Some(SourceProduct::Guided { family: 9 }))
    );

    assert_eq!(captured_profile(&mine_row(u16::MAX, u16::MAX), &Default::default()), Ok(None));
    assert!(captured_profile(&mine_row(26, 0), &Default::default()).is_err());
    assert!(captured_profile(&mine_row(7, 3), &Default::default()).is_err());
}
