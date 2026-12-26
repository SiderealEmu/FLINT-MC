//! Scores and teams as plugins have them (`plugin_scores.rs`): the same ones commands have.

use super::environment_tests::join;
use super::redstone_tests::sim;
use crate::plugin::{Host, Objective, ScorePlace, Team, TeamSide, TextColour};

fn objective(name: &str, display: &str, criteria: &str) -> Objective {
    Objective { name: name.into(), display: display.into(), criteria: criteria.into(), hearts: false }
}

fn team(name: &str) -> Team {
    Team {
        name: name.into(),
        display: "Reds".into(),
        colour: Some(TextColour::Red),
        prefix: "§l[R] ".into(),
        suffix: String::new(),
        friendly_fire: false,
        see_invisible: true,
        name_tags: TeamSide::OwnTeam,
        death_messages: TeamSide::Everyone,
        pushes: TeamSide::OtherTeams,
    }
}

#[test]
fn scores_are_the_games_own() {
    let mut s = sim("plugin-scores");
    let (a, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let name = s.players.get(&a).unwrap().snap.name.to_string();
    assert!(Host::objectives(&*s).is_empty());
    s.set_objective(&objective("points", "§6Points", "dummy")).unwrap();
    s.set_objective(&objective("points", "§6Points", "dummy")).unwrap();
    assert!(s.set_objective(&objective("points", "x", "deathCount")).unwrap_err().contains("remove it first"));
    assert!(s.set_objective(&objective("other", "x", "nonsense")).unwrap_err().contains("nonsense"));
    assert_eq!(s.cmd.scores.objectives.len(), 1);
    assert!(s.show_objective(ScorePlace::Sidebar, Some("nothing")).is_err());
    s.show_objective(ScorePlace::Sidebar, Some("points")).unwrap();
    assert_eq!(s.cmd.scores.slots()[1].as_deref(), Some("points"));

    assert_eq!(Host::score(&*s, &name, "points"), None);
    assert_eq!(Host::set_score(&mut *s, &name, "points", 5, true), Ok(5));
    assert_eq!(Host::set_score(&mut *s, &name, "points", -2, true), Ok(3));
    assert_eq!(Host::set_score(&mut *s, "Lobby", "points", 9, false), Ok(9));
    assert_eq!(Host::set_score(&mut *s, "Alpha", "points", 3, false), Ok(3));
    s.console_command(&format!("scoreboard players add {name} points 0"), false);
    let mut want = vec![("Lobby".to_string(), 9), ("Alpha".into(), 3), (name.clone(), 3)];
    want[1..].sort();
    assert_eq!(Host::scores(&*s, "points"), want);
    assert!(Host::reset_score(&mut *s, "Alpha", "points") && !Host::reset_score(&mut *s, "Alpha", "points"));
    assert!(Host::set_score(&mut *s, &name, "nothing", 1, false).is_err());
    s.set_objective(&Objective { hearts: true, ..objective("life", "Life", "health") }).unwrap();
    assert!(Host::set_score(&mut *s, &name, "life", 1, false).unwrap_err().contains("only the game"));

    // The owner's words stay where a plugin says the same: they can be more than codes.
    s.console_command(r#"scoreboard objectives modify points displayname {"text":"Punkte","bold":true}"#, false);
    let seen = Host::objectives(&*s)[0].clone();
    assert_eq!(seen.display, "§r§lPunkte§r");
    let before = s.cmd.scores.objectives[0].display.clone();
    s.set_objective(&seen).unwrap();
    assert_eq!(s.cmd.scores.objectives[0].display, before);

    assert!(Host::remove_objective(&mut *s, "points") && !Host::remove_objective(&mut *s, "points"));
    assert!(s.cmd.scores.slots()[1].is_none() && Host::scores(&*s, "points").is_empty());
}

#[test]
fn teams_are_the_games_own() {
    let mut s = sim("plugin-teams");
    let (a, _rx) = join(&mut s, [0.5, -60.0, 0.5]);
    let name = s.players.get(&a).unwrap().snap.name.to_string();
    assert!(Host::join_team(&mut *s, &name, "red").is_err());
    Host::set_team(&mut *s, &team("red")).unwrap();
    let t = s.cmd.scores.team("red").unwrap();
    assert_eq!((t.color, t.friendly_fire, &*t.nametag, &*t.collision, &*t.death_messages), (12, false, "hideForOtherTeams", "pushOwnTeam", "always"));
    Host::join_team(&mut *s, &name, "red").unwrap();
    Host::join_team(&mut *s, "Lobby", "red").unwrap();
    assert_eq!((Host::team_of(&*s, &name), Host::team_members(&*s, "red")), (Some("red".into()), vec![name.clone(), "Lobby".into()]));
    // Changed, with its members in it; and what a command changes is what a plugin sees.
    Host::set_team(&mut *s, &Team { friendly_fire: true, pushes: TeamSide::OwnTeam, ..team("red") }).unwrap();
    s.console_command("team modify red nametagVisibility hideForOwnTeam", false);
    s.console_command("team modify red color blue", false);
    let now = Host::teams(&*s).remove(0);
    assert_eq!((now.friendly_fire, now.pushes, now.name_tags, now.colour), (true, TeamSide::OwnTeam, TeamSide::OtherTeams, Some(TextColour::Blue)));
    assert_eq!((&*now.prefix, &*now.display), ("§l[R] ", "Reds"));
    assert_eq!(Host::team_members(&*s, "red").len(), 2);
    assert!(Host::leave_team(&mut *s, "Lobby") && !Host::leave_team(&mut *s, "Lobby"));
    assert!(Host::remove_team(&mut *s, "red") && !Host::remove_team(&mut *s, "red"));
    assert_eq!(Host::team_of(&*s, &name), None);
}
