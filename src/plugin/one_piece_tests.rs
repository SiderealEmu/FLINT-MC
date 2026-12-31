//! Which calls put the areas of a world together (`State::host`, docs/multicore-ticking.md): while
//! players are far apart, several cores work on those areas, and all but one stop for such a call. So a
//! new one is not to be among them by accident.

/// All that do so today, or do in some cases. The guide says what to use instead
/// (plugin-sdk/guide/events.md, "Players far apart, on several cores").
const NEED_THE_WHOLE_WORLD: &str = "
    add_ban add_score add_to_stash advancements allow_list away_items bans biome_looks boost_glide break_block_as
    close_form close_menu copy_building create_world dismount dragon_fight draw_map explode fade_screen find_place
    find_player follow_blocks forget_recipe get_away_player get_ban get_border get_known_player grant_advancement
    hide_player hold_chunks hold_still join_team kick known_players known_trades land_structure learn_recipe
    leave_team lift_ban lift_structure load_chunk loot_with menu_items merge_entity_data mount move_away_player
    move_camera move_structure new_map objectives open_away_items open_disposal open_inventory open_mod_channel
    open_trades open_workstation operators place_building place_feature place_structure place_template
    player_address player_language portal_exit raids release_camera release_chunks remove_group remove_objective
    remove_stash remove_team remove_template remove_world reset_score respawn_dragon revoke_advancement roll_loot
    run_command run_command_as run_quietly save_building save_template send_to_mod set_allowed set_away_slot
    set_biome set_biome_looks set_border set_command_names set_difficulty set_disguise set_ending set_flight
    set_game_mode set_game_rule set_group set_in_love set_inventory set_lead set_map_markers set_member set_name_tag
    set_objective set_operator set_owner set_player_border set_pose set_respawn_point set_score set_server_list
    set_server_setting set_sitting set_skin set_spawn_location set_spawning set_stash_item set_statistic set_team
    set_time_of_day set_trades set_unnoticed_by set_value set_villager_trades set_weather show_book show_form
    show_menu show_objective show_own_body show_player sit_at sit_down sitters spawn_entity spawn_npc
    spawn_structure start_raid stash_items stashes statistic_of stop_raid stop_sound team_members team_of teams
    template_blocks templates top_statistic transfer villager_trades
";

/// The functions of the `State` a plugin's calls come to: whether it is a call itself, its name, and its text.
fn functions() -> Vec<(bool, &'static str, String)> {
    let (mut all, mut of): (Vec<(bool, &str, String)>, Option<bool>) = (Vec::new(), None);
    let mut inside = false;
    for line in include_str!("runtime.rs").lines() {
        if line.starts_with("impl") {
            of = line.ends_with("State {").then_some(line.contains("server::Host for"));
        }
        let head = line.strip_prefix("    ").map(|l| l.trim_start_matches("pub ").trim_start_matches("pub(super) ").trim_start_matches("pub(crate) "));
        if let (Some(call), Some(rest)) = (of, head.and_then(|l| l.strip_prefix("fn "))) {
            all.push((call, rest.split(['(', '<']).next().unwrap(), String::new()));
            inside = true;
        }
        if inside {
            let text = &mut all.last_mut().unwrap().2;
            text.push_str(line);
            text.push('\n');
        }
        inside &= line != "    }";
    }
    all
}

#[test]
fn no_new_call_needs_the_whole_world_unnoticed() {
    let all = functions();
    let uses = |text: &str, name: &str| text.contains(&format!("self.{name}(")) || text.contains(&format!("self.{name}::<"));
    // What goes through `host` itself, or through something that does.
    let mut ways = vec!["host", "commanding"];
    while let Some((_, more, _)) = all.iter().find(|(call, name, text)| !call && !ways.contains(name) && ways.iter().any(|w| uses(text, w))) {
        ways.push(more);
    }
    assert!(ways.contains(&"build"), "the text is read wrongly: {ways:?}");
    let calls: Vec<_> = all.iter().filter(|f| f.0).collect();
    assert!(calls.len() > 490, "the text is read wrongly: {} calls", calls.len());
    let known: Vec<&str> = NEED_THE_WHOLE_WORLD.split_whitespace().collect();
    let need = |text: &str| ways.iter().any(|w| uses(text, w));
    let new: Vec<_> = calls.iter().filter(|(_, name, text)| need(text) && !known.contains(name)).map(|f| f.1).collect();
    assert!(
        new.is_empty(),
        "{new:?} would put all areas of a world together, so that only one core works on it. Take the lightest way that is right: `lightly` (players, the server), \
         `meeting` (what one player alone is sent or keeps), `touching` (an entity), `seeing`, `beside`, `around`, `changing` (blocks and what is near). \
         If there is none, put it in the list here, and say so in flint.wit and in the table of plugin-sdk/guide/events.md with what to use instead."
    );
    let lighter: Vec<_> = known.iter().filter(|k| !calls.iter().any(|(_, name, text)| name == *k && need(text))).collect();
    assert!(lighter.is_empty(), "{lighter:?} do not need the whole world any more: take them out of the list here, and of the table in plugin-sdk/guide/events.md");
}
