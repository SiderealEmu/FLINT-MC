//! A wishing well: `/wish` asks what somebody wishes for, and it takes its time to come true.
//!
//! What this shows is how things follow each other: a question and its answer, a countdown, work on
//! another core, a search for a place. Each wish is a task (`tasks::start`) that reads from top to
//! bottom, with an `await` where it waits, and several players can wish at once. The plugin itself
//! only knows who is wishing.
//!
//! - `/wish` makes a wish, and `/unwish` (or `/nevermind`) takes it back while it is under way.
//! - While anybody wishes, the well bubbles once a second.

use flint_plugin::prelude::*;
use flint_plugin::tasks::Task;
use std::collections::HashMap;

#[derive(Default)]
struct Wishes {
    /// Who is wishing, and the task that sees to it.
    under_way: HashMap<String, Task>,
    /// How often the well has bubbled since somebody began.
    bubbles: u32,
}

const WISHES: [(&str, &str); 3] =
    [("A diamond", "minecraft:diamond"), ("The way to the next desert", "minecraft:compass"), ("A lucky number", "minecraft:rabbit_foot")];

/// A wish from the question to its end. Whoever leaves meanwhile has wished in vain: an error ends it.
async fn wish(player: Player) -> Result<(), String> {
    let form = WISHES.iter().fold(Form::menu("The wishing well", "What do you wish for?"), |form, (wish, icon)| form.button(wish).with_item(icon));
    let FormResponse::Button(which) = tasks::ask(&player, &form).await? else {
        player.send_message("§7The well stays silent.");
        return Ok(());
    };
    for left in [3, 2, 1] {
        player.send_title(&format!("§b{left}"), "");
        tasks::sleep(20).await;
    }
    // Three seconds are a long time: the player as they are now.
    let player = server::get_player(player.id).ok_or("they left before it came true")?;
    match which {
        0 => player.give_stack(&ItemStack::new("minecraft:diamond", 1).named("§bA wish"))?,
        1 => match tasks::place(Ok(player.block_pos().find_biome("minecraft:desert")?)).await? {
            Some(found) => player.send_message(&format!("§eThere is sand around {} {}.", found.pos.x, found.pos.z)),
            None => player.send_message("§eThere is no desert anywhere near."),
        },
        _ => {
            let number = tasks::job("lucky number", player.uuid.as_bytes()).await?;
            player.send_message(&format!("§eYour lucky number is {}.", String::from_utf8_lossy(&number)));
        }
    }
    Ok(())
}

impl Wishes {
    fn begin(&mut self, player: &Player) -> Result<(), String> {
        if self.under_way.contains_key(&player.uuid) {
            return Err("One wish at a time".into());
        }
        if self.under_way.is_empty() {
            self.bubbles = 0;
            tasks::every(20, |me: &mut Wishes| {
                me.bubbles += 1;
                server::broadcast(&format!("§9The well bubbles ({}).", me.bubbles));
                // The clock stops by itself once nobody wishes any more.
                if me.under_way.is_empty() { Outcome::Cancel } else { Outcome::Allow }
            });
        }
        let (who, wisher) = (player.uuid.clone(), player.clone());
        let task = tasks::start(async move {
            let end = wish(wisher).await;
            // However it ended, they may make another one.
            tasks::with(|me: &mut Wishes| me.under_way.remove(&who));
            end
        });
        self.under_way.insert(player.uuid.clone(), task);
        Ok(())
    }
}

impl Plugin for Wishes {
    fn enable() -> Result<Self, String> {
        Command::new("wish").description("Make a wish at the well").form([]).run(|me: &mut Wishes, call| me.begin(call.me()?))?;
        Command::new("unwish").description("Take a wish back that has not come true yet").alias("nevermind").form([]).run(|me: &mut Wishes, call| {
            let task = me.under_way.remove(&call.me()?.uuid).ok_or("You have wished for nothing")?;
            task.cancel();
            server::reply("§7Never mind, then.");
            Ok(())
        })?;
        Ok(Self::default())
    }

    /// The work for a lucky number, on another core: there is no game here, and no `self`.
    fn run_job(_name: String, input: Vec<u8>) -> Result<Vec<u8>, String> {
        let number = (0..5_000_000u32).fold(input.iter().map(|&b| u32::from(b)).sum::<u32>(), |n, i| n.wrapping_mul(31).wrapping_add(i));
        Ok((number % 100).to_string().into_bytes())
    }
}

flint_plugin::export!(Wishes);
