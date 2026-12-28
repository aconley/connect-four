//! Tests of whole tournaments.

use std::time::Duration;

use c4_core::Column;
use c4_players::{ChosenMove, Game, Player, PlayerError, SearchLimits};
use c4_referee::{
    GameRecord, Standing, Termination, TournamentSettings, player_from_spec, run_tournament,
};

fn players(specs: &[&str]) -> Vec<Box<dyn Player>> {
    let player = |spec: &&str| player_from_spec(spec, 0, Duration::from_secs(10)).unwrap();
    specs.iter().map(player).collect()
}

fn settings(games_per_pairing: u32) -> TournamentSettings {
    TournamentSettings {
        games_per_pairing,
        opening_moves: 4,
        seed: 0,
        limits: SearchLimits::default(),
    }
}

/// Runs a tournament and returns the standings and the games.
fn play(
    players: &mut [Box<dyn Player>],
    settings: &TournamentSettings,
) -> (Vec<Standing>, Vec<GameRecord>) {
    let mut records = Vec::new();
    let standings = run_tournament(players, settings, |record| records.push(record.clone()));
    (standings, records)
}

fn opening(record: &GameRecord) -> &[Column] {
    &record.moves[..record.opening_moves]
}

#[test]
fn every_player_meets_every_other_and_moves_first_in_turn() {
    let mut players = players(&["random:1", "random:2", "random:3"]);
    let (standings, records) = play(&mut players, &settings(2));
    let mut pairings: Vec<_> = records
        .iter()
        .map(|record| (record.first.clone(), record.second.clone()))
        .collect();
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
fn both_games_of_a_pair_share_the_opening_and_swap_sides() {
    // An odd number of games, so that the last pair has one game.
    let mut players = players(&["random", "greedy"]);
    let (_, records) = play(&mut players, &settings(7));
    assert_eq!(records.len(), 7);
    for pair in records.chunks(2) {
        assert_eq!(pair[0].opening_moves, 4);
        assert_eq!(pair[0].first, "random:0");
        if let [first, second] = pair {
            assert_eq!(opening(first), opening(second));
            assert_eq!(
                (&second.first, &second.second),
                (&first.second, &first.first)
            );
        }
    }
    assert!(records.iter().any(|r| opening(r) != opening(&records[0])));
}

#[test]
fn every_pairing_has_the_same_openings() {
    let mut players = players(&["random:1", "random:2", "random:3"]);
    let (_, records) = play(&mut players, &settings(4));
    let openings: Vec<_> = records.iter().map(opening).collect();
    assert_eq!(openings[..4], openings[4..8]);
    assert_eq!(openings[..4], openings[8..]);
}

#[test]
fn the_seeds_decide_the_tournament() {
    let games = |seed| {
        let settings = TournamentSettings {
            seed,
            ..settings(6)
        };
        play(&mut players(&["greedy:1", "random:2"]), &settings).1
    };
    assert_eq!(games(7), games(7));
    assert_ne!(games(7), games(8));
}

#[test]
fn greedy_rates_above_random_and_the_tallies_add_up() {
    let games = 40;
    let (standings, records) = play(&mut players(&["random", "greedy"]), &settings(games));
    let [random, greedy] = &standings[..] else {
        panic!("two players have two standings");
    };
    assert_eq!(random.tally.name, "random:0");
    assert!(greedy.elo > random.elo);
    let (greedy, random) = (&greedy.tally, &random.tally);
    assert_eq!(greedy.wins + greedy.draws + greedy.losses, games);
    assert_eq!(greedy.wins, random.losses);
    assert_eq!(greedy.losses, random.wins);
    assert_eq!(greedy.draws, random.draws);
    assert!(records.iter().all(|r| r.termination == Termination::Normal));
}

#[test]
#[should_panic(expected = "too many opening moves")]
fn too_many_opening_moves_are_refused() {
    let settings = TournamentSettings {
        opening_moves: 7,
        ..settings(2)
    };
    play(&mut players(&["random", "greedy"]), &settings);
}

/// Fails from the third move of the game on.
struct FailsLate;

impl Player for FailsLate {
    fn name(&self) -> &str {
        "fails"
    }

    fn choose_move(
        &mut self,
        game: &Game,
        _limits: &SearchLimits,
    ) -> Result<ChosenMove, PlayerError> {
        if game.moves().len() >= 2 {
            return Err(PlayerError::Failed("out of ideas".to_owned()));
        }
        let mut legal = game.position().legal_moves();
        let column = legal.next().ok_or(PlayerError::GameOver)?;
        Ok(ChosenMove::without_evaluation(column))
    }
}

#[test]
fn a_player_that_fails_loses() {
    let mut players = players(&["greedy"]);
    players.push(Box::new(FailsLate));
    let (standings, records) = play(&mut players, &settings(2));
    let endings: Vec<_> = records.iter().map(|r| r.termination).collect();
    assert_eq!(endings, [Termination::PlayerFailure; 2]);
    assert_eq!(standings[1].tally.losses, 2);
}
