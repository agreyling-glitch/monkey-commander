use super::*;
use create::Selection;

#[test]
fn selections_never_double_count_a_nested_folder() {
    let mut chosen = Selection::default();
    chosen.toggle("/SD/Games/Saves".into(), true);
    chosen.toggle("/SD/Games2".into(), true);
    chosen.toggle("/SD/Games".into(), true);
    chosen.toggle("/sd/GAMES/Quest".into(), true);
    assert_eq!(chosen.folders.len(), 2);
    chosen.toggle("/SD/Games".into(), false);
    assert_eq!(
        chosen.folders.into_iter().collect::<Vec<_>>(),
        ["/SD/Games2"]
    );
}

#[test]
fn restore_never_selects_an_uncertain_or_replacement_row_by_default() {
    use recovery::{initial_selection, needs_confirmation};
    let states = [
        Status::Missing,
        Status::Uncertain,
        Status::Different("digest".into()),
        Status::Identical,
        Status::Blocked("mounted".into()),
    ];
    assert_eq!(
        initial_selection(&[0, 1, 2, 3, 4], Some(&states)),
        [0].into()
    );
    assert!(initial_selection(&[1, 2], Some(&states)).is_empty());
    assert_eq!(initial_selection(&[0, 2], None), [0, 2].into());
    assert!(needs_confirmation("a", "b", 0));
    assert!(needs_confirmation("a", "a", 1));
    assert!(!needs_confirmation("a", "a", 0));
}
