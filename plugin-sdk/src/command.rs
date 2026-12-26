//! Commands: adding them, the ways they are written, and what their parts were given.

use crate::{BlockPos, CommandGiven, CommandPart, CommandSpec, CommandValue, Dimension, Entity, ItemStack, Location, Player, server};

/// Builds a [`CommandSpec`] and registers it.
///
/// ```ignore
/// Command::new("warp")
///     .description("Places to go to")
///     .form([part::word("go"), part::name("place", "places")])
///     .form([part::word("go"), part::name("place", "places"), part::players("who")])
///     .form([part::word("list")])
///     .register()?;
/// ```
///
/// Without a [`form`](Command::form) it takes any words, which come to
/// [`Plugin::on_command`](crate::Plugin::on_command) as they were typed.
pub struct Command(CommandSpec);

impl Command {
    pub fn new(name: &str) -> Command {
        Command(CommandSpec {
            name: name.to_string(),
            description: String::new(),
            usage: format!("/{name}"),
            aliases: Vec::new(),
            op_level: 0,
            permission: None,
            forms: Vec::new(),
        })
    }
    pub fn description(mut self, d: &str) -> Command {
        self.0.description = d.to_string();
        self
    }
    /// How to use it, shown when it is used wrongly. (One with a [`form`](Command::form) needs none.)
    pub fn usage(mut self, u: &str) -> Command {
        self.0.usage = u.to_string();
        self
    }
    pub fn alias(mut self, a: &str) -> Command {
        self.0.aliases.push(a.to_string());
        self
    }
    /// The operator level needed (0: everyone, the default).
    pub fn op_level(mut self, level: u8) -> Command {
        self.0.op_level = level;
        self
    }
    /// A permission the player needs instead of the level (`"gems.give"`: the plugin's
    /// id, a dot, then a name). Players the server's owner gives it to may use the
    /// command, players it is taken from may not, and for everyone else the level set
    /// with [`Command::op_level`] decides (unless [`permission::declare`](crate::permission::declare)
    /// gave the permission another default).
    pub fn permission(mut self, node: &str) -> Command {
        self.0.permission = Some(node.to_string());
        self
    }
    /// One way to write it, made of the parts in [`part`]. A command with several gets one call for
    /// each; `form([])` is the name alone. Both editions show and complete them, only what fits one
    /// of them reaches the plugin, and [`Command::given`] has what was typed, worked out.
    pub fn form(mut self, parts: impl IntoIterator<Item = CommandPart>) -> Command {
        if self.0.usage == format!("/{}", self.0.name) {
            self.0.usage.clear();
        }
        self.0.forms.push(parts.into_iter().collect());
        self
    }
    pub fn register(self) -> Result<(), String> {
        server::register_command(&self.0)
    }

    /// In [`Plugin::on_command`](crate::Plugin::on_command): what the parts of the command were
    /// given.
    pub fn given() -> Given {
        Given(server::command_values())
    }
}

/// The parts commands are made of ([`Command::form`]). Each has a name, by which [`Given`] knows it
/// and which players see: `/gems give <to> <count>`.
///
/// Selectors such as `@a` are for operators of level 2 and up, as in the game's own commands.
pub mod part {
    use crate::{CommandPart, CommandTakes};
    use std::ops::RangeInclusive;

    fn made(name: &str, takes: CommandTakes) -> CommandPart {
        CommandPart { name: name.to_string(), takes }
    }
    /// This word itself.
    pub fn word(word: &str) -> CommandPart {
        made(word, CommandTakes::Word)
    }
    /// One of these words. [`text`](super::Given::text) has it.
    pub fn choice(name: &str, words: &[&str]) -> CommandPart {
        made(name, CommandTakes::Choice(words.iter().map(|w| w.to_string()).collect()))
    }
    /// `true` or `false`.
    pub fn yes_no(name: &str) -> CommandPart {
        made(name, CommandTakes::YesNo)
    }
    /// A whole number.
    pub fn whole(name: &str, among: RangeInclusive<i32>) -> CommandPart {
        made(name, CommandTakes::Whole((*among.start(), *among.end())))
    }
    /// A number.
    pub fn number(name: &str, among: RangeInclusive<f64>) -> CommandPart {
        made(name, CommandTakes::Number((*among.start(), *among.end())))
    }
    /// A length of time: `90s`, `2d` or a number of ticks. [`whole`](super::Given::whole) has the
    /// ticks.
    pub fn time(name: &str) -> CommandPart {
        made(name, CommandTakes::Time)
    }
    /// One player who is here.
    pub fn player(name: &str) -> CommandPart {
        made(name, CommandTakes::Player)
    }
    /// Players who are here: one by name, or those a selector finds.
    pub fn players(name: &str) -> CommandPart {
        made(name, CommandTakes::Players)
    }
    /// One entity (`@n[type=cow]`).
    pub fn entity(name: &str) -> CommandPart {
        made(name, CommandTakes::Entity)
    }
    /// Entities (`@e[type=cow]`).
    pub fn entities(name: &str) -> CommandPart {
        made(name, CommandTakes::Entities)
    }
    /// A point: `10 64 -3.5`, `~ ~1 ~`, `^ ^ ^5`.
    pub fn position(name: &str) -> CommandPart {
        made(name, CommandTakes::Position)
    }
    /// Where a block is: `10 64 -3`, `~ ~-1 ~`.
    pub fn block_position(name: &str) -> CommandPart {
        made(name, CommandTakes::BlockPosition)
    }
    /// An item, the game's or a plugin's.
    pub fn item(name: &str) -> CommandPart {
        made(name, CommandTakes::Item)
    }
    /// A block, the game's or a plugin's.
    pub fn block(name: &str) -> CommandPart {
        made(name, CommandTakes::Block)
    }
    /// A dimension: `the_nether`.
    pub fn dimension(name: &str) -> CommandPart {
        made(name, CommandTakes::Dimension)
    }
    /// One of the names in a list of the plugin's own, which it tells with
    /// `server::set_command_names(list, &names)`. Others can be typed too: say so with
    /// `server::refuse` when there is none of that name.
    pub fn name(name: &str, list: &str) -> CommandPart {
        made(name, CommandTakes::Name(list.to_string()))
    }
    /// One word, or several in quotes. Java completes it with what
    /// [`Plugin::on_complete`](crate::Plugin::on_complete) says.
    pub fn text(name: &str) -> CommandPart {
        made(name, CommandTakes::Text)
    }
    /// All the rest of the line; only as the last part.
    pub fn rest(name: &str) -> CommandPart {
        made(name, CommandTakes::Rest)
    }
}

/// What the parts of the command being handled were given ([`Command::given`]).
///
/// <!-- code: fn give(to: Option<Player>, count: Option<i32>) {} fn top() {} -->
/// ```ignore
/// let given = Command::given();
/// match given.parts()[..] {
///     ["give", "to", "count"] => give(given.player("to"), given.whole("count")),
///     ["top"] => top(),
///     _ => {}
/// }
/// ```
#[derive(Clone, Debug)]
pub struct Given(Vec<CommandGiven>);

macro_rules! given {
    ($($(#[$doc:meta])* $name:ident: $($case:ident)|+ => $of:ty;)*) => {
        $($(#[$doc])* pub fn $name(&self, part: &str) -> Option<$of> {
            match self.value(part)? {
                $(CommandValue::$case(v) => Some(v.clone().into()),)+
                _ => None,
            }
        })*
    };
}

impl Given {
    /// The names of the parts that were typed, in their order: which form it is.
    pub fn parts(&self) -> Vec<&str> {
        self.0.iter().map(|g| g.name.as_str()).collect()
    }
    /// Whether this part was typed.
    pub fn has(&self, part: &str) -> bool {
        self.value(part).is_some()
    }
    /// What a part was given, whatever it is.
    pub fn value(&self, part: &str) -> Option<&CommandValue> {
        self.0.iter().find(|g| g.name == part).map(|g| &g.value)
    }
    /// A word, a choice, a name, a text or the rest of the line.
    pub fn text(&self, part: &str) -> Option<&str> {
        match self.value(part)? {
            CommandValue::Text(s) => Some(s),
            _ => None,
        }
    }
    given! {
        /// `true` or `false`.
        yes_no: YesNo => bool;
        /// A whole number, or a time in ticks.
        whole: Whole => i32;
        number: Number => f64;
        player: Player => Player;
        entity: Entity => Entity;
        /// A point, with the way whoever runs the command looks.
        position: Position => Location;
        block_position: BlockPosition => BlockPos;
        /// One of the item.
        item: Item => ItemStack;
        /// A block with the properties that were typed: `minecraft:oak_stairs[facing=east]`.
        block: Block => String;
        dimension: Dimension => Dimension;
    }
    /// The players a part named (none if it was not typed).
    pub fn players(&self, part: &str) -> Vec<Player> {
        match self.value(part) {
            Some(CommandValue::Players(p)) => p.clone(),
            Some(CommandValue::Player(p)) => vec![p.clone()],
            _ => Vec::new(),
        }
    }
    /// The entities a part named (none if it was not typed).
    pub fn entities(&self, part: &str) -> Vec<Entity> {
        match self.value(part) {
            Some(CommandValue::Entities(e)) => e.clone(),
            Some(CommandValue::Entity(e)) => vec![e.clone()],
            _ => Vec::new(),
        }
    }
}
