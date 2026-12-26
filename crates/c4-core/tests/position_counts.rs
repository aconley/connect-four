//! Counts the positions of the first moves and compares them with the known
//! numbers, <https://oeis.org/A212693>. A mistake in the rules, such as a
//! missed win or one that wraps around the board, would change them.

use std::collections::HashSet;

use c4_core::Position;

/// The number of distinct positions after 0, 1, 2, ... moves.
const COUNTS: [usize; 13] = [
    1, 7, 49, 238, 1120, 4263, 16422, 54859, 184275, 558186, 1662623, 4568683, 12236101,
];

/// Checks the counts up to `plies` moves.
fn check_counts(plies: usize) {
    // Of a position and its mirror image, only the one found first is kept, so
    // the sets stay half as large. This checks `mirrored` as well.
    let mut positions = HashSet::from([Position::new()]);
    for (ply, &expected) in COUNTS.iter().enumerate().take(plies + 1) {
        let count: usize = positions
            .iter()
            .map(|position| {
                if *position == position.mirrored() {
                    1
                } else {
                    2
                }
            })
            .sum();
        assert_eq!(count, expected, "after {ply} moves");
        if ply == plies {
            break;
        }
        let mut next = HashSet::new();
        for position in &positions {
            // A position that is already won has no legal moves, so it is
            // counted but not played on.
            for column in position.legal_moves() {
                let after = position.after(column);
                if !next.contains(&after.mirrored()) {
                    next.insert(after);
                }
            }
        }
        positions = next;
    }
}

#[test]
fn counts_match_up_to_8_moves() {
    check_counts(8);
}

#[test]
#[ignore = "takes too long without optimization"]
fn counts_match_up_to_12_moves() {
    check_counts(12);
}
