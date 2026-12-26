//! Tests of whole tournaments, on British Donuts because it is solved at once.

use std::time::Duration;

use c4_core::{Move, Rules, Square};
use c4_players::{Game, Player, PlayerError, SearchLimits};
use c4_referee::{Standing, Termination, player_from_spec, run_tournament};

const RULES: Rules = Rules::BRITISH_DONUTS;

fn players(specs: &[&str]) -> Vec<Box<dyn Player>> {
    let player = |spec: &&str| player_from_spec(spec, 0, Duration::from_secs(10)).unwrap();
    specs.iter().map(player).collect()
}

fn play(players: &mut [Box<dyn Player>], games_per_pair: u32) -> Vec<Standing> {
    let limits = SearchLimits::default();
    run_tournament(players, games_per_pair, RULES, &limits, |_| ())
}

#[test]
fn every_player_meets_every_other_and_moves_first_in_turn() {
    let mut pairings = Vec::new();
    let standings = run_tournament(
        &mut players(&["random:1", "random:2", "random:3"]),
        2,
        RULES,
        &SearchLimits::default(),
        |record| pairings.push((record.first.clone(), record.second.clone())),
    );
    pairings.sort();
    let expected = [(1, 2), (1, 3), (2, 1), (2, 3), (3, 1), (3, 2)];
    let expected = expected.map(|(a, b)| (format!("random:{a}"), format!("random:{b}")));
    assert_eq!(pairings, expected);
    for standing in standings {
        let tally = standing.tally;
        assert_eq!(tally.wins + tally.draws + tally.losses, 4);
    }
}

#[test]
fn stronger_players_get_higher_ratings_and_better_grades() {
    let standings = play(&mut players(&["random", "hard", "greedy"]), 30);
    let [random, hard, greedy] = &standings[..] else {
        panic!("three players have three standings");
    };
    assert_eq!(random.tally.name, "random:0");
    assert!(hard.elo > greedy.elo && greedy.elo > random.elo);
    let points_lost = |s: &Standing| s.grade.points_lost_per_placement();
    assert_eq!(points_lost(hard), 0.0);
    assert!(points_lost(greedy) > 0.0);
    assert!(points_lost(random) > points_lost(greedy));
}

#[test]
fn grades_go_to_the_right_player_whoever_moves_first() {
    // An odd number of games, so that one pair ends on another turn than it began.
    let standings = play(&mut players(&["perfect:1", "random", "perfect:2"]), 3);
    assert_eq!(standings[0].grade.mistakes, 0);
    assert!(standings[1].grade.mistakes > 0);
    assert_eq!(standings[2].grade.mistakes, 0);
}

#[test]
fn a_draw_counts_the_same_for_both_players() {
    // At the default komi, perfect play is a draw.
    let standings = play(&mut players(&["perfect:1", "perfect:2"]), 4);
    for standing in standings {
        assert_eq!(standing.tally.draws, 4);
        assert_eq!(standing.elo, 0.0);
    }
}

/// Places one piece, and fails when it has to place another.
struct FailsAtSecondMove;

impl Player for FailsAtSecondMove {
    fn name(&self) -> &str {
        "fails"
    }

    fn choose_move(
        &mut self,
        game: &Game,
        _limits: &SearchLimits,
    ) -> Result<Option<Move>, PlayerError> {
        if game.moves().len() >= 2 {
            return Err(PlayerError::Failed("out of ideas".to_owned()));
        }
        let square = game.position().legal_placements().iter().next();
        Ok(square.map(|square: Square| Move::Place(square)))
    }
}

#[test]
fn a_player_that_fails_loses_and_its_moves_are_still_graded() {
    let mut players = players(&["greedy"]);
    players.push(Box::new(FailsAtSecondMove));
    let mut endings = Vec::new();
    let limits = SearchLimits::default();
    let standings = run_tournament(&mut players, 2, RULES, &limits, |record| {
        endings.push(record.termination)
    });
    assert_eq!(endings, [Termination::PlayerFailure; 2]);
    assert_eq!(standings[1].tally.losses, 2);
    assert_eq!(standings[1].grade.placements, 2);
}
