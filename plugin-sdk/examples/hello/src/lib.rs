//! The smallest useful Flint plugin: a welcome message and a `/hello` command. Both work
//! the same for Java and Bedrock players.

use flint_plugin::prelude::*;

struct Hello;

impl Plugin for Hello {
    fn enable() -> Result<Self, String> {
        Command::new("hello").description("Say hello").usage("/hello [name]").register()?;
        flint_plugin::info!("ready");
        Ok(Hello)
    }

    fn on_join(&mut self, player: Player) -> Outcome {
        // (Who stays online while Flint updates itself was greeted when they came.)
        if player.carried_over() {
            return Outcome::Allow;
        }
        let edition = match player.edition {
            Edition::Java => "Java",
            Edition::Bedrock => "Bedrock",
        };
        player.send_message(&format!("§aWelcome, {}! §7You joined from {edition} Edition.", player.name));
        Outcome::Allow
    }

    fn on_command(&mut self, sender: CommandSender, _command: String, args: Vec<String>) -> Outcome {
        let who = args.first().map(String::as_str).unwrap_or(sender.name());
        server::reply(&format!("§eHello, {who}!"));
        Outcome::Allow
    }
}

flint_plugin::export!(Hello);
