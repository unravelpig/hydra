//! "What do I play?": the library's games for the time there is, each with why.

use hydra_core::library::LibraryGame;

/// Why a game is suggested.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reason {
    /// The story's end is within reach: the hours left.
    Finish(f64),
    /// Begun and left: the days since, and the hours left when known.
    GoOn(i64, Option<f64>),
    /// Not begun, and short: the story's hours.
    Short(f64),
    /// Not begun: the story's hours when known.
    Start(Option<f64>),
}

#[derive(Clone, Debug)]
pub struct Candidate {
    pub key: String,
    pub installed: bool,
    pub played_hours: f64,
    /// The usual length of the story.
    pub story_hours: Option<f64>,
    pub days_since: Option<i64>,
}

/// The candidates for `hours` of play, the best first.
pub fn rank(candidates: &[Candidate], hours: f64) -> Vec<(String, Reason)> {
    let mut list: Vec<(f64, String, Reason)> = candidates
        .iter()
        .map(|game| {
            let left = game
                .story_hours
                .map(|story| story - game.played_hours)
                .filter(|left| *left > 0.);
            let begun = game.played_hours > 0.2;
            let (mut score, reason) = match (begun, left) {
                (true, Some(left)) if left <= hours => (100., Reason::Finish(left)),
                (true, left) => {
                    let days = game.days_since.unwrap_or(365);
                    // a game left long ago takes a while to get back into
                    let fresh = match days {
                        0..=7 => 40.,
                        8..=30 => 30.,
                        31..=120 => 15.,
                        _ => 4.,
                    };
                    let short_sit = if hours <= 1. { 25. } else { 10. };
                    // past the usual length: probably finished
                    let over = game.story_hours.is_some() && left.is_none();
                    (
                        fresh + short_sit - if over { 40. } else { 0. },
                        Reason::GoOn(days, left),
                    )
                }
                (false, Some(left)) if left <= hours => (85., Reason::Finish(left)),
                (false, Some(story)) if story <= 12. => (
                    // a new game wants more than half an hour
                    if hours <= 0.5 { 18. } else { 38. },
                    Reason::Short(story),
                ),
                (false, story) => (
                    if hours >= 3. { 34. } else if hours <= 1. { 6. } else { 18. },
                    Reason::Start(story),
                ),
            };
            if game.installed {
                score += 30.;
            }
            (score, game.key.clone(), reason)
        })
        .collect();
    // (alike: as they came, the last played first)
    list.sort_by(|a, b| b.0.total_cmp(&a.0));
    list.into_iter().map(|(_, key, reason)| (key, reason)).collect()
}

/// The library's games worth suggesting.
pub fn candidates(library: &[LibraryGame], story: impl Fn(&str) -> Option<f64>) -> Vec<Candidate> {
    let now = chrono::Utc::now();
    let mut games: Vec<(&LibraryGame, bool)> = library
        .iter()
        .filter(|game| !game.flag("isDeleted") && !game.flag("completed"))
        .map(|game| (game, hydra_bp_data::library_page::is_playable(game)))
        .filter(|(_, installed)| *installed)
        .collect();
    // the installed ones first: the length of each is a question to the
    // service, so not every game of a large library is looked at
    games.sort_by_key(|(game, installed)| {
        (
            !*installed,
            std::cmp::Reverse(game.str("lastTimePlayed").map(str::to_string)),
        )
    });
    games
        .into_iter()
        .take(40)
        .map(|(game, installed)| Candidate {
            key: game.id().to_string(),
            installed,
            played_hours: game.displayed_play_time() / 3_600_000.,
            story_hours: story(game.id()),
            days_since: game
                .str("lastTimePlayed")
                .and_then(|date| chrono::DateTime::parse_from_rfc3339(date).ok())
                .map(|date| (now - date.with_timezone(&chrono::Utc)).num_days().max(0)),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(key: &str, played: f64, story: Option<f64>, days: Option<i64>) -> Candidate {
        Candidate {
            key: key.into(),
            installed: true,
            played_hours: played,
            story_hours: story,
            days_since: days,
        }
    }

    #[test]
    fn suits_the_time_there_is() {
        let games = [
            game("nearly", 18.5, Some(20.), Some(60)),
            game("going", 10., Some(60.), Some(2)),
            game("short", 0., Some(6.), None),
            game("huge", 0., Some(90.), None),
            game("over", 80., Some(40.), Some(1)),
        ];
        let first = |hours| rank(&games, hours)[0].0.clone();
        assert_eq!(first(0.5), "going");
        assert_eq!(first(2.), "nearly");
        assert_eq!(rank(&games, 2.)[0].1, Reason::Finish(1.5));
        let order: Vec<String> = rank(&games, 0.5).into_iter().map(|(k, _)| k).collect();
        assert!(order.iter().position(|k| k == "huge") > order.iter().position(|k| k == "short"));
        // what is on the device goes first
        let mut away = game("away", 10., Some(60.), Some(2));
        away.installed = false;
        assert_eq!(rank(&[away, game("here", 10., Some(60.), Some(2))], 1.)[0].0, "here");
    }
}
