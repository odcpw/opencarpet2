use sha2::{Digest, Sha256};
use sim_ai_policy::{
    ACTION_LOGITS, AiBotController, AiModManifest, AiModPolicyEntry, AiPersonality, AiSkillTier,
    JsonPolicyCheckpoint, OBS_DIM, QuantizedLinear, QuantizedMlpPolicy, action_to_command,
    from_carpetai_bytes, from_json_bytes, greedy_masked, load_ai_mod_dir, quantize_obs_f32_to_i8,
    sample_masked,
};

fn fixture() -> JsonPolicyCheckpoint {
    let mut weights = vec![0; OBS_DIM * ACTION_LOGITS];
    weights[0] = 2;
    JsonPolicyCheckpoint {
        metadata: serde_json::json!({"name":"fixture"}),
        layers: vec![QuantizedLinear {
            in_dim: OBS_DIM,
            out_dim: ACTION_LOGITS,
            weights,
            bias: (0..ACTION_LOGITS)
                .map(|x| i32::try_from(x).unwrap())
                .collect(),
            scale_q16: 65536,
        }],
    }
}

#[test]
fn json_binary_roundtrip_and_corruption() {
    let checkpoint = fixture();
    let json = serde_json::to_vec(&checkpoint).unwrap();
    assert_eq!(from_json_bytes(&json).unwrap(), checkpoint);
    let mut bytes = checkpoint.to_carpetai_bytes().unwrap();
    let (metadata, policy) = from_carpetai_bytes(&bytes).unwrap();
    assert_eq!(metadata, checkpoint.metadata);
    assert_eq!(policy.layers(), checkpoint.layers);
    let mut obs = [0; OBS_DIM];
    obs[0] = 3;
    assert_eq!(policy.forward_q8(&obs)[0], 6);
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    assert!(
        from_carpetai_bytes(&bytes)
            .unwrap_err()
            .contains("checksum")
    );
    bytes[0] = 0;
    assert!(from_carpetai_bytes(&bytes).is_err());
    let mut bad = checkpoint;
    bad.layers[0].in_dim -= 1;
    assert!(bad.to_carpetai_bytes().is_err());
}

#[test]
fn rejects_invalid_header_dimensions_and_trailing_payload() {
    let bytes = fixture().to_carpetai_bytes().unwrap();
    let mut wrong_version = bytes.clone();
    wrong_version[4] = 2;
    assert!(from_carpetai_bytes(&wrong_version).is_err());
    assert!(from_carpetai_bytes(&bytes[..12]).is_err());

    let metadata_len = u32::from_le_bytes(bytes[5..9].try_into().unwrap()) as usize;
    let hash_offset = 9 + metadata_len;
    let payload_offset = hash_offset + 32;
    let mut wrong_shape = bytes.clone();
    wrong_shape[payload_offset + 1..payload_offset + 5].copy_from_slice(&1_u32.to_le_bytes());
    let digest = Sha256::digest(&wrong_shape[payload_offset..]);
    wrong_shape[hash_offset..payload_offset].copy_from_slice(&digest);
    assert!(from_carpetai_bytes(&wrong_shape).is_err());

    let mut trailing = bytes;
    trailing.push(0);
    let digest = Sha256::digest(&trailing[payload_offset..]);
    trailing[hash_offset..payload_offset].copy_from_slice(&digest);
    assert!(from_carpetai_bytes(&trailing).is_err());
}

#[test]
fn seeded_policies_and_replay_are_reproducible() {
    let first = QuantizedMlpPolicy::builtin_seed_policy(AiPersonality::CoopWingman);
    let second = QuantizedMlpPolicy::builtin_seed_policy(AiPersonality::CoopWingman);
    assert_eq!(first, second);
    assert_ne!(
        first,
        QuantizedMlpPolicy::builtin_seed_policy(AiPersonality::CastleRusher)
    );
    let mut a = AiBotController::new(first, AiSkillTier::Sorcerer);
    let mut b = AiBotController::new(second, AiSkillTier::Sorcerer);
    let mask = [true; ACTION_LOGITS];
    let obs = [12; OBS_DIM];
    for tick in 0_u32..12 {
        let rng = [tick.wrapping_mul(1_234_567); 7];
        assert_eq!(
            a.step(&obs, &mask, rng).unwrap(),
            b.step(&obs, &mask, rng).unwrap()
        );
        assert_eq!(a.digest(), b.digest());
    }
}

#[test]
fn masks_ties_sampling_and_extreme_values() {
    let logits = [10, 10, 100, i32::MIN];
    let mask = [true, true, false, true];
    assert_eq!(greedy_masked(&logits, &mask).unwrap(), 0);
    for rng in [0, 1, u32::MAX / 2, u32::MAX] {
        let result = sample_masked(&logits, &mask, 256, rng).unwrap();
        assert!(mask[result]);
        assert_eq!(sample_masked(&logits, &mask, 256, rng).unwrap(), result);
    }
    assert!(greedy_masked(&logits, &[false; 4]).is_err());
    assert!(sample_masked(&logits, &[true; 3], 256, 0).is_err());
    assert_eq!(sample_masked(&logits, &mask, 0, 0).unwrap(), 0);
}

#[test]
fn multilayer_relu_requantization_and_bounds() {
    let mut first = QuantizedLinear {
        in_dim: OBS_DIM,
        out_dim: 2,
        weights: vec![0; OBS_DIM * 2],
        bias: vec![10, -10],
        scale_q16: 32768,
    };
    first.weights[0] = 2;
    let mut last = QuantizedLinear {
        in_dim: 2,
        out_dim: ACTION_LOGITS,
        weights: vec![0; 2 * ACTION_LOGITS],
        bias: vec![0; ACTION_LOGITS],
        scale_q16: 65536,
    };
    last.weights[0] = 3;
    last.weights[1] = 100;
    let policy = QuantizedMlpPolicy::new(vec![first.clone(), last.clone()]).unwrap();
    let mut obs = [0; OBS_DIM];
    obs[0] = 5;
    assert_eq!(policy.forward_q8(&obs)[0], 30);
    first.bias[0] = i32::MAX;
    assert!(QuantizedMlpPolicy::new(vec![first, last]).is_err());
    let mut floats = [0.0; OBS_DIM];
    floats[0] = f32::NAN;
    floats[1] = f32::INFINITY;
    floats[2] = -1.0;
    assert_eq!(&quantize_obs_f32_to_i8(&floats)[..3], &[0, 127, -127]);
}

#[test]
fn controller_cadence_mapping_damping_and_digest() {
    let mut cp = fixture();
    cp.layers[0].bias.fill(0);
    let indices = [1, 2, 8, 0, 1, 1, 3];
    let offsets = [0, 3, 6, 15, 24, 26, 28];
    let mut mask = [false; ACTION_LOGITS];
    for (offset, index) in offsets.into_iter().zip(indices) {
        mask[offset + index] = true;
    }
    let policy = QuantizedMlpPolicy::new(cp.layers).unwrap();
    let mut a = AiBotController::new(policy.clone(), AiSkillTier::Apprentice);
    let mut b = AiBotController::new(policy, AiSkillTier::Apprentice);
    let obs = [0; OBS_DIM];
    let first = a.step(&obs, &mask, [0; 7]).unwrap();
    assert_eq!(first, b.step(&obs, &mask, [0; 7]).unwrap());
    assert_eq!(a.digest(), b.digest());
    assert_eq!((first.opcode, first.argument_1, first.flags), (40, 2, 0x39));
    assert_eq!((first.roll, first.pitch), (31, -32));
    let second = a.step(&obs, &mask, [u32::MAX; 7]).unwrap();
    assert_eq!(second.opcode, 0);
    assert!(second.roll > first.roll);
    assert_ne!(a.digest(), b.digest());
    assert!(action_to_command([0, 0, 0, 0, 0, 0, 28]).is_err());
    mask[1] = false;
    mask[0] = true;
    assert_eq!(a.step(&obs, &mask, [0; 7]).unwrap().flags & 3, 0);
}

#[test]
fn mod_discovery_verifies_hash_and_paths() {
    let dir = std::env::temp_dir().join(format!("sim-ai-policy-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let bytes = fixture().to_carpetai_bytes().unwrap();
    std::fs::write(dir.join("bot.carpetai"), &bytes).unwrap();
    let hash = Sha256::digest(&bytes)
        .iter()
        .fold(String::new(), |mut output, b| {
            use std::fmt::Write;
            write!(output, "{b:02x}").unwrap();
            output
        });
    let mut manifest = AiModManifest {
        schema: "carpet-ai-mod/v1".into(),
        id: "test".into(),
        name: "Test".into(),
        version: "1".into(),
        author: "test".into(),
        policies: vec![AiModPolicyEntry {
            personality: AiPersonality::CoopWingman,
            role: sim_ai_policy::AiModRole::CoopWingman,
            path: "bot.carpetai".into(),
            sha256: hash,
        }],
    };
    let save = |m: &AiModManifest| {
        std::fs::write(dir.join("ai-mod.json"), serde_json::to_vec(m).unwrap()).unwrap();
    };
    save(&manifest);
    assert_eq!(load_ai_mod_dir(&dir).unwrap().policies.len(), 1);
    manifest.policies[0].sha256 = "00".into();
    save(&manifest);
    assert!(load_ai_mod_dir(&dir).is_err());
    manifest.policies[0].path = "../bot.carpetai".into();
    save(&manifest);
    assert!(load_ai_mod_dir(&dir).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn squad_order_conditioning_and_digest_change() {
    use sim_ai_policy::{SQUAD_ORDER_OBS_OFFSET, SquadOrder};
    let mut obs = [0_i8; OBS_DIM];
    SquadOrder::AttackTarget.apply_to_obs_q8(&mut obs);
    assert_eq!(obs[SQUAD_ORDER_OBS_OFFSET..SQUAD_ORDER_OBS_OFFSET + 4], [0, 0, 127, 0]);
    let mut obs_f = [0.0_f32; OBS_DIM];
    SquadOrder::DefendCastle.apply_to_obs_f32(&mut obs_f);
    assert_eq!(obs_f[SQUAD_ORDER_OBS_OFFSET..SQUAD_ORDER_OBS_OFFSET + 4], [0.0, 0.0, 0.0, 1.0]);

    let policy = QuantizedMlpPolicy::builtin_seed_policy(AiPersonality::CoopWingman);
    let mut bot = AiBotController::new(policy, AiSkillTier::Sorcerer);
    let d0 = bot.digest();
    bot.set_squad_order(SquadOrder::Escort);
    assert_eq!(bot.squad_order(), SquadOrder::Escort);
    assert_ne!(bot.digest(), d0);
    let mask = [true; ACTION_LOGITS];
    bot.step(&[0; OBS_DIM], &mask, [7; 7]).unwrap();
    bot.set_squad_order(SquadOrder::GatherMana);
    bot.step(&[0; OBS_DIM], &mask, [11; 7]).unwrap();
}

#[test]
fn release_inference_performance() {
    if cfg!(debug_assertions) {
        return;
    }
    let policy = QuantizedMlpPolicy::builtin_seed_policy(AiPersonality::AggressiveDuelist);
    let obs = [42; OBS_DIM];
    for _ in 0..100 {
        std::hint::black_box(policy.forward_q8(std::hint::black_box(&obs)));
    }
    let iterations = 2000;
    let start = std::time::Instant::now();
    for _ in 0..iterations {
        std::hint::black_box(policy.forward_q8(std::hint::black_box(&obs)));
    }
    let micros = start.elapsed().as_secs_f64() * 1_000_000.0 / f64::from(iterations);
    eprintln!("release inference: {micros:.3} microseconds");
    assert!(micros < 150.0, "inference took {micros:.3} microseconds");
}
