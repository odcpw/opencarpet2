use super::{BehaviorSelector, ResolvedSourceVisit, SourceRoute, handles_multipart};
use crate::campaign::{dispatch::ExistingHandler, spec::BehaviorKey};
use crate::native_world::{ArenaCursorRow, ArenaObjectKind};

#[test]
fn multipart_unmatched_dynamic_falls_through_but_imported_reaches_residual() {
    let dynamic = SourceRoute::Dynamic(ArenaCursorRow {
        source_slot: 1,
        generation: 0,
        kind: ArenaObjectKind::AuthoredClass5,
    });
    let mut visit = ResolvedSourceVisit {
        key: BehaviorKey {
            dispatch_site: 0,
            selector: BehaviorSelector::ClassAction {
                class: 5,
                action: 232,
            },
        },
        handler: ExistingHandler::MultipartFamily,
        route: dynamic,
        phase: None,
        player_resources: None,
    };
    assert!(!handles_multipart(&visit, dynamic));
    assert!(handles_multipart(&visit, SourceRoute::Imported));
    visit.key.selector = BehaviorSelector::ClassAction {
        class: 5,
        action: 26,
    };
    assert!(handles_multipart(&visit, dynamic));
    visit.key.selector = BehaviorSelector::ClassAction {
        class: 4,
        action: 26,
    };
    assert!(!handles_multipart(&visit, dynamic));
}
