use super::*;

fn row(index: u16, group: i16) -> AuthoredFeature {
    AuthoredFeature {
        index,
        kind: 10,
        subtype: 8,
        tile_x: 0,
        tile_y: 0,
        activation_group: group,
        word_10: 0,
        stage_tag: 0,
        parameter_1: 0,
        parameter_2: 0,
        parameter_3: 0,
    }
}

#[test]
fn source_visits_consume_disabled_rows_only_on_consuming_broadcasts() {
    let features = [row(3, 7), row(0, 7), row(1, 7), row(2, 9)];
    let mut activation = GroupActivation::default();
    let mut receipt = Vec::new();
    assert_eq!(
        activation
            .remaining_rows(&features, 7)
            .iter()
            .map(|row| row.index)
            .collect::<Vec<_>>(),
        [1, 3]
    );
    activation.record_visit(1, false, &mut receipt);
    assert_eq!(activation.remaining_rows(&features, 7).len(), 2);
    // A disabled model-8 constructor still consumes its row before it returns null.
    activation.record_visit(1, true, &mut receipt);
    assert_eq!(
        activation
            .remaining_rows(&features, 7)
            .iter()
            .map(|row| row.index)
            .collect::<Vec<_>>(),
        [3]
    );
    assert_eq!(receipt, [1, 1]);
    assert_eq!(
        resolve_dispatch_rows(&features, &[3, 20, 1, 3])
            .iter()
            .map(|row| row.index)
            .collect::<Vec<_>>(),
        [3, 1, 3]
    );
}
