use super::*;

#[test]
#[ignore = "requires the local owner HD collection and prepared campaign"]
fn hd_art_changes_world_samples_at_the_same_resolution_and_preserves_replay() {
    let root = crate::find_repo_root().unwrap();
    let scratch = crate::TemporaryProfile::new(&root, "sdl-hd-art").unwrap();
    let mut rt = Runtime::bootstrap_with_profile(&root, false, scratch.0.clone()).unwrap();
    let mut art =
        sim_capi::HdArtPresentation::open(&root.join("private/generated/hd-owner-pack"))
            .unwrap();
    for (index, mission) in ["night_spire", "payahandra_ruins", "spider_cave"]
        .iter()
        .enumerate()
    {
        rt.start_mission(Some(&format!("level.magic_carpet_2.{mission}")), index > 0)
            .unwrap();
        let mut fly = json!({"longitudinal":"coast", "lateral":"neutral", "roll_axis":0,
            "pitch_axis":0, "cast_selected":false, "cast_left":false, "cast_right":false,
            "show_objective":false, "recover_player":false});
        // Let the opening palette flash finish, then fly before comparing the two views.
        for turn in 0..57 {
            if turn == 45 {
                fly["longitudinal"] = json!("accelerate");
            }
            fly["elapsed_centiseconds"] = json!(if turn % 3 == 2 { 4 } else { 3 });
            rt.step_session(&fly).unwrap();
        }
        let (generation, tick) = rt.session_counters().unwrap();
        let mut stock = vec![0; 640 * 480];
        let mut stock_palette = [0; 768];
        rt.copy_source_high(generation, tick, &mut stock, &mut stock_palette, false)
            .unwrap();
        let before = rt.save_replay_json().unwrap();
        let saved_world = rt.save_game_state().unwrap();
        let mut enhanced = vec![0; 640 * 480];
        let mut palette = [0; 768];
        art.render(
            rt.handle,
            generation,
            tick,
            false,
            &mut enhanced,
            &mut palette,
        )
        .unwrap();
        assert_eq!(stock_palette, palette);
        let changed = stock.iter().zip(&enhanced).filter(|(a, b)| a != b).count();
        assert!(changed > 0, "{mission} must use enhanced subpixels");
        eprintln!("{mission} at the same 640×480 projection: {changed} changed pixel indices");
        assert!(
            before == rt.save_replay_json().unwrap(),
            "{mission} art altered replay"
        );
        assert!(
            saved_world == rt.save_game_state().unwrap(),
            "{mission} art altered the saved world"
        );
        if let Some(dir) = std::env::var_os("MC2_HD_ART_REVIEW_DIR") {
            let mut fb = crate::gfx::FrameBuf::new(640, 480);
            for (label, indices) in [("original", &stock), ("enhanced", &enhanced)] {
                fb.blit_indexed_rgb8(indices, &palette, 640, 480);
                let path = Path::new(&dir).join(format!("{mission}-{label}.ppm"));
                crate::write_ppm(path.to_str().unwrap(), &fb).unwrap();
            }
        }
        rt.return_to_title().unwrap();
    }
}
