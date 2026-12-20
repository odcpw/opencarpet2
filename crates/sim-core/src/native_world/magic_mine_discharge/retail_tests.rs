use super::captured_profile;

fn mine_row(family: u16, tier: u16) -> super::EntitySnapshot {
    let mut mine =
        crate::world::terrain::cave_features::new_event(3, 1, crate::Position::default());
    mine.class = 10;
    mine.model = 78;
    mine.record[58..60].copy_from_slice(&family.to_le_bytes());
    mine.record[56..58].copy_from_slice(&tier.to_le_bytes());
    mine
}

#[test]
fn retail_profiles_and_mine_life_match_all_owner_spell_rows() {
    let path = std::env::var_os("MC_SPELLS_DAT").map_or_else(
        || {
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../private/remc2-native-runtime/CD_Files/DATA/SPELLS.DAT")
        },
        std::path::PathBuf::from,
    );
    let bytes = std::fs::read(path).expect("retail SPELLS.DAT");
    assert_eq!(bytes.len(), 26 * 80);
    for family in 0..26_u8 {
        for tier in 0..3_u8 {
            let offset = usize::from(family) * 80 + 2 + usize::from(tier) * 26;
            let field = |at: usize| {
                i32::from_le_bytes(bytes[offset + at..offset + at + 4].try_into().unwrap())
            };
            let profile = crate::spell_activation::spell_tier_profile(family, tier).unwrap();
            let castle = if family == 23 {
                [50_000, 70_000, 90_000][usize::from(tier)]
            } else {
                field(8)
            };
            assert_eq!(
                i32::from(profile.subspell_index),
                field(0),
                "family {family}, tier {tier} power"
            );
            assert_eq!(
                profile.max_mana,
                field(4),
                "family {family}, tier {tier} cost"
            );
            assert_eq!(
                profile.mana_regen, castle,
                "family {family}, tier {tier} castle"
            );
            assert_eq!(
                profile.word_0x30,
                u16::from_le_bytes([bytes[offset + 22], bytes[offset + 23]]),
                "family {family}, tier {tier} cooldown"
            );
            let captured = captured_profile(&mine_row(u16::from(family), u16::from(tier)), &Default::default())
                .unwrap()
                .unwrap();
            assert_eq!(
                captured.life,
                bytes[offset + 24],
                "family {family}, tier {tier} life"
            );
            assert_eq!(
                captured.damage, profile.subspell_index,
                "family {family}, tier {tier} damage"
            );
        }
    }
}
