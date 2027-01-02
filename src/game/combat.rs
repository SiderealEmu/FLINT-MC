//! Fighting rules. Flint runs one game for Java and Bedrock players, so one set of rules
//! decides how melee works for everyone, whichever edition they play on (`[combat]` in
//! flint.toml). The two presets are the two editions' own rules:
//!
//! - `java`: ported from vanilla 26.4.1 (`Player.attack`, `LivingEntity.knockback`).
//! - `bedrock`: measured on Mojang's Bedrock Dedicated Server 1.26.71 with
//!   `tools/bedrock_diff` (two scripted players hitting each other); the numbers in this
//!   file are those measurements, see docs/combat.md.
//!
//! This file is the rules and their arithmetic only; `sim/melee.rs` applies them.

/// Which edition's version of a rule applies.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Flavor {
    Java,
    Bedrock,
}

/// How Bedrock players are shown the attack cooldown (their game has no meter for it).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Indicator {
    Off,
    ActionBar,
    Title,
}

/// Java's attack indicator, as its client draws it (`Gui.extractCrosshair`, `extractItemHotbar`):
/// what a Bedrock player with the look's pack is shown (src/looks).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[derive(serde::Serialize, serde::Deserialize)]
pub enum Meter {
    #[default]
    Off,
    /// Recharging: how many of the 16 columns under the crosshair are filled, and how many of
    /// the 18 rows beside the hotbar.
    Filling { columns: u8, rows: u8 },
    /// Recharged, and pointing at something alive.
    Ready,
}

impl Meter {
    /// `aims`: something alive that is within reach is in the crosshair.
    pub fn at(ticker: u32, attack_speed: f64, aims: bool) -> Meter {
        let delay = recharge_ticks(attack_speed);
        let f = ticker as f32 / delay;
        if f < 1.0 {
            Meter::Filling { columns: (f * 17.0) as u8, rows: (f * 19.0) as u8 }
        } else if aims && delay > 5.0 {
            Meter::Ready
        } else {
            Meter::Off
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rules {
    /// Java's attack cooldown: a swing before the weapon has recharged does less damage.
    pub cooldown: bool,
    /// Java's sweeping sword attacks.
    pub sweep: bool,
    /// Weapon damage and the damage enchantments.
    pub damage: Flavor,
    /// When a hit is critical and what the bonus multiplies.
    pub crits: Flavor,
    /// How far and which way a hit throws its target.
    pub knockback: Flavor,
    /// Entity reach the server accepts on top of the player's own (vanilla Java: 3 blocks,
    /// room for lag).
    pub reach_buffer: f64,
    /// Blocks of block reach accepted beyond a player's own (`canInteractWithBlock`).
    pub block_reach_buffer: f64,
    pub indicator: Indicator,
    /// Bedrock players hold anything in the off hand, as Java players do.
    pub any_offhand: bool,
}

impl Rules {
    pub const fn java() -> Rules {
        Rules {
            cooldown: true,
            sweep: true,
            damage: Flavor::Java,
            crits: Flavor::Java,
            knockback: Flavor::Java,
            reach_buffer: 3.0,
            block_reach_buffer: 1.0,
            indicator: Indicator::ActionBar,
            any_offhand: false,
        }
    }

    pub const fn bedrock() -> Rules {
        Rules {
            cooldown: false,
            sweep: false,
            damage: Flavor::Bedrock,
            crits: Flavor::Bedrock,
            knockback: Flavor::Bedrock,
            reach_buffer: 3.0,
            block_reach_buffer: 1.0,
            indicator: Indicator::ActionBar,
            any_offhand: false,
        }
    }
}

impl Default for Rules {
    fn default() -> Self {
        Rules::java()
    }
}

/// Whether a player's client is owed the speed the server gave it (`Entity.syncVelocity`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Owed {
    #[default]
    Nothing,
    /// It was hurt, but not pushed: Java's server sends the speed even so, which stops the
    /// player short.
    Hurt,
    /// It was pushed.
    Push,
}

/// Per-player state the rules need between ticks.
#[derive(Clone, Debug, Default)]
pub struct MeleeState {
    /// Vanilla's server-side `deltaMovement` of a player: what jumps and pushes leave, and
    /// gravity's pull (sim/player_motion.rs). Java's knockback starts from it, which is why
    /// hitting a jumping player throws them differently.
    pub server_vel: [f64; 3],
    /// Vanilla's `onGround`: what the client last said, or what the server's own move of the
    /// player found since.
    pub grounded: bool,
    /// Where it was when it was last asked what holds it up.
    pub footing: Footing,
    /// Vanilla's `verticalCollisionBelow`: whether the last move down, the client's or the
    /// server's own, was stopped by something.
    pub stopped_below: bool,
    /// How far the server's copy of the player got in its last move from where the client
    /// says the player is (it goes back there, but shoves others from here).
    pub slid: [f64; 3],
    /// `server_vel` goes to the client at the end of the tick.
    pub owed: Owed,
    /// How the client last moved in one tick (vanilla `getKnownMovement`) and when.
    pub known: [f64; 3],
    pub known_tick: u64,
    /// The player swung at something or at nothing and the weapon has not recharged yet:
    /// the time a Bedrock player's cooldown meter is drawn (not after just changing items).
    pub meter_armed: bool,
    /// The cooldown meter is on a Bedrock player's screen.
    pub meter_shown: bool,
    /// The meter's last drawing (steps filled), so that it is only sent when it changes.
    pub meter_step: u8,
    /// Java's indicator as last sent to a Bedrock player with the look's pack, and the
    /// player's age then.
    pub drawn: Meter,
    pub drawn_at: u32,
    /// The tick in which the client was last told of the blocks under its feet
    /// (`lastSupportedBlocksSend`).
    pub support_told: u64,
    /// The rules have no attack cooldown (set when the player joins): an attack speed
    /// modifier then recharges the weapon at once.
    pub no_cooldown: bool,
}

/// Where somebody on the ground stands (`Entity.checkSupportingBlock`), and how they came there:
/// with nothing below, what they have just stepped off still holds them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Footing {
    pub at: [f64; 3],
    pub came: [f64; 3],
}

/// `Player.getAttackStrengthScale(0.5)`: how far the weapon has recharged, 0..=1.
pub fn charge(rules: &Rules, ticker: u32, attack_speed: f64) -> f32 {
    if !rules.cooldown {
        return 1.0;
    }
    let delay = (1.0 / attack_speed * 20.0) as f32;
    ((ticker as f32 + 0.5) / delay).clamp(0.0, 1.0)
}

/// Ticks a full recharge takes (`getCurrentItemAttackStrengthDelay`).
pub fn recharge_ticks(attack_speed: f64) -> f32 {
    (1.0 / attack_speed.max(1e-4) * 20.0) as f32
}

/// Total attack damage of a held item in Bedrock Edition (hand included), for the items
/// whose damage differs from Java's. Measured on BDS 1.26.71: a sword does its tier's
/// number, an axe one less, pickaxes and hoes two less, shovels and spears three less.
pub fn bedrock_attack_damage(item: &str) -> Option<f32> {
    match item {
        "trident" => return Some(9.0),
        "mace" => return Some(6.0),
        _ => {}
    }
    let (tier, kind) = item.split_once('_')?;
    let sword = match tier {
        "wooden" | "golden" => 5.0,
        "stone" | "copper" => 6.0,
        "iron" => 7.0,
        "diamond" => 8.0,
        "netherite" => 9.0,
        _ => return None,
    };
    let less = match kind {
        "sword" => 0.0,
        "axe" => 1.0,
        "pickaxe" | "hoe" => 2.0,
        "shovel" | "spear" => 3.0,
        _ => return None,
    };
    Some(sword - less)
}

/// What Sharpness adds: Java 0.5 a level plus 0.5, Bedrock 1.25 a level rounded down.
pub fn sharpness_bonus(flavor: Flavor, level: u8) -> f32 {
    if level == 0 {
        return 0.0;
    }
    match flavor {
        Flavor::Java => 0.5 * level as f32 + 0.5,
        Flavor::Bedrock => (1.25 * level as f32).floor(),
    }
}

/// The attacker's side of a swing, before the target is touched.
#[derive(Clone, Copy, Debug)]
pub struct SwingIn {
    /// The attack damage attribute (hand 1, weapons more, Strength...).
    pub attr_damage: f32,
    /// What the held item's damage is in Bedrock Edition minus what it is in Java (0 for
    /// items that do the same, or whose damage a component overrides).
    pub bedrock_item_delta: f32,
    /// Sharpness and friends against this target, by the damage flavor.
    pub enchant_bonus: f32,
    /// `Item.getAttackDamageBonus`: a falling mace's extra, not scaled by the recharge.
    pub smash_bonus: f32,
    /// `charge`.
    pub scale: f32,
    pub sprinting: bool,
    pub falling: bool,
    pub on_ground: bool,
    pub climbing: bool,
    pub in_water: bool,
    pub blind: bool,
    pub riding: bool,
    pub target_living: bool,
    /// Holding a sword (`#minecraft:swords`).
    pub sword: bool,
    /// Horizontal speed the client last reported, squared, and the movement speed attribute.
    pub known_speed_sq: f64,
    pub move_speed: f64,
}

/// What a swing will do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Swing {
    /// The weapon or its enchantments have any strength at all: without, nothing is hit. (With it
    /// even a blow of no damage is one, when a pack's enchantment takes all of it away.)
    pub strikes: bool,
    /// Damage dealt to the target (before its armour).
    pub total: f32,
    /// The weapon's part after the recharge scale (and the critical bonus under Java's
    /// rule): what a sweep's side damage is worked out from.
    pub base: f32,
    /// The enchantments' part.
    pub magic: f32,
    pub scale: f32,
    /// Recharged past 90% (always, without the cooldown).
    pub full: bool,
    pub crit: bool,
    /// A sprinting hit: extra knockback.
    pub sprint_knock: bool,
    pub sweep: bool,
}

/// `MaceItem.getAttackDamageBonus`: what a fall of this many blocks adds (4 a block up to 3,
/// 2 a block up to 8, then 1), and half a point a block for each level of Density. Mojang's
/// Bedrock server gives Density for whole blocks only.
pub fn smash_bonus(flavor: Flavor, fall: f64, density: u8) -> f32 {
    let by_height = if fall <= 3.0 {
        4.0 * fall
    } else if fall <= 8.0 {
        12.0 + 2.0 * (fall - 3.0)
    } else {
        22.0 + fall - 8.0
    };
    let blocks = if flavor == Flavor::Bedrock { fall.floor() } else { fall };
    (by_height + (0.5 * density as f32) as f64 * blocks) as f32
}

/// `Player.attack` up to the hit, by the rules.
pub fn swing(rules: &Rules, i: &SwingIn) -> Swing {
    let scale = i.scale;
    let full = scale > 0.9;
    let mut base = i.attr_damage;
    if rules.damage == Flavor::Bedrock {
        base = (base + i.bedrock_item_delta).max(0.0);
    }
    // Java scales the enchantments with the recharge, and the weapon by its square.
    let magic = scale * i.enchant_bonus;
    base *= 0.2 + scale * scale * 0.8;
    let strikes = base > 0.0 || magic > 0.0;
    if strikes {
        base += i.smash_bonus;
    }
    let airborne = i.falling && !i.on_ground && !i.climbing && !i.in_water && !i.blind && !i.riding && i.target_living;
    let (crit, sprint_knock) = match rules.crits {
        // Java: only a recharged swing, and not while sprinting (that is a knockback hit).
        Flavor::Java => (full && airborne && !i.sprinting, i.sprinting && full),
        // Bedrock: any falling hit, sprinting or not.
        Flavor::Bedrock => (airborne, i.sprinting && full),
    };
    let total = match (crit, rules.crits) {
        (false, _) => base + magic,
        // Java's critical hit multiplies the weapon only.
        (true, Flavor::Java) => {
            base *= 1.5;
            base + magic
        }
        // Bedrock's multiplies the enchantments too (measured: iron sword with Sharpness V,
        // falling, 19.5 = (7 + 6) x 1.5).
        (true, Flavor::Bedrock) => (base + magic) * 1.5,
    };
    // `isSweepAttack`: a recharged sword swing from the ground that is neither critical nor
    // a sprint hit, while moving no faster than a walk.
    let sweep = rules.sweep && full && !crit && !sprint_knock && i.on_ground && i.sword && i.known_speed_sq < (i.move_speed * 2.5) * (i.move_speed * 2.5);
    Swing { strikes, total, base, magic, scale, full, crit, sprint_knock, sweep }
}

/// Damage a sweep does to each bystander: 1 plus the sweeping ratio of the weapon's damage,
/// plus the enchantments against that bystander, by the recharge (`doSweepAttack`).
pub fn sweep_damage(sweep_ratio: f32, base: f32, enchant_bonus: f32, scale: f32) -> f32 {
    (1.0 + sweep_ratio * base + enchant_bonus) * scale
}

/// The target as knockback needs it.
#[derive(Clone, Copy, Debug)]
pub struct Target {
    /// Its velocity as the rule sees it: for Java's rule vanilla's server-side one
    /// (`MeleeState::server_vel`), for Bedrock's the real one.
    pub vel: [f64; 3],
    pub on_ground: bool,
    /// Knockback resistance, 0..=1.
    pub resistance: f64,
}

/// A horizontal direction of length 1 (`fallback` when the two are on the same spot, which
/// vanilla replaces by a tiny random direction).
pub fn unit(x: f64, z: f64, fallback: [f64; 2]) -> [f64; 2] {
    let l = (x * x + z * z).sqrt();
    if l * l < 1.0e-5 {
        let l = (fallback[0] * fallback[0] + fallback[1] * fallback[1]).sqrt().max(1e-9);
        return [fallback[0] / l, fallback[1] / l];
    }
    [x / l, z / l]
}

/// Java's `LivingEntity.knockback(power, xd, zd)`: `towards` points from the target to
/// where the push comes from; the target is thrown the other way.
pub fn knock_java(t: &Target, vel: [f64; 3], power: f64, towards: [f64; 2]) -> [f64; 3] {
    let power = power * (1.0 - t.resistance);
    if power <= 0.0 {
        return vel;
    }
    [vel[0] / 2.0 - towards[0] * power, if t.on_ground { (vel[1] / 2.0 + power).min(0.4) } else { vel[1] }, vel[2] / 2.0 - towards[1] * power]
}

/// Bedrock: the velocity a hit leaves its target with (BDS 1.26.71, measured). Everything
/// points away from the attacker, wherever it looks; the target is lifted in the air too;
/// a sprint hit and the Knockback enchantment add a second, flatter push on top of half
/// of the first.
///
/// - plain hit from rest: 0.4 flat, 0.4 up
/// - sprint hit: 0.6 flat, 0.32 up
/// - Knockback I: 0.66 flat, 0.338 up; II: 1.12 flat, 0.4 up
/// - sprint + Knockback II: 1.52 flat, 0.4 up
/// - two netherite pieces (resistance 0.2), sprint hit: 0.48 flat, 0.2684 up
pub fn knockback_bedrock(t: &Target, away: [f64; 2], sprint: bool, knockback_level: u8) -> [f64; 3] {
    let r = (1.0 - t.resistance).max(0.0);
    if r <= 0.0 {
        return t.vel;
    }
    let mut v = [t.vel[0] / 2.0 + away[0] * 0.4 * r, (t.vel[1] / 2.0 + 0.48 * r).min(0.4), t.vel[2] / 2.0 + away[1] * 0.4 * r];
    let f = (if sprint { 0.4 } else { 0.0 } + 0.46 * knockback_level as f64) * r;
    if f > 0.0 {
        v = [v[0] / 2.0 + away[0] * f, (v[1] / 2.0 + 0.3 * f).min(0.4), v[2] / 2.0 + away[1] * f];
    }
    v
}

/// Bedrock: an attacker whose hit a shield stopped is thrown back itself (measured from
/// rest: 0.6 flat, 0.4 up).
pub fn shield_recoil_bedrock(t: &Target, away_from_defender: [f64; 2]) -> [f64; 3] {
    let r = (1.0 - t.resistance).max(0.0);
    [t.vel[0] / 2.0 + away_from_defender[0] * 0.6 * r, (t.vel[1] / 2.0 + 0.48 * r).min(0.4), t.vel[2] / 2.0 + away_from_defender[1] * 0.6 * r]
}

/// The cooldown meter drawn for Bedrock players: ten dots, the recharged ones dark, like
/// Geyser's (Bedrock's font has the glyph and the two greys).
pub const METER_STEPS: u8 = 10;

pub fn meter_step(scale: f32) -> u8 {
    ((scale.clamp(0.0, 1.0) * METER_STEPS as f32).floor() as u8).min(METER_STEPS)
}

pub fn meter_text(step: u8) -> String {
    let done = step.min(METER_STEPS) as usize;
    let mut s = String::with_capacity(40);
    s.push_str("\u{a7}8");
    for _ in 0..done {
        s.push('\u{2d9}');
    }
    s.push_str("\u{a7}7");
    for _ in done..METER_STEPS as usize {
        s.push('\u{2d9}');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-4
    }

    fn input() -> SwingIn {
        SwingIn {
            attr_damage: 6.0,
            bedrock_item_delta: 1.0,
            enchant_bonus: 0.0,
            smash_bonus: 0.0,
            scale: 1.0,
            sprinting: false,
            falling: false,
            on_ground: true,
            climbing: false,
            in_water: false,
            blind: false,
            riding: false,
            target_living: true,
            sword: true,
            known_speed_sq: 0.0,
            move_speed: 0.1,
        }
    }

    #[test]
    fn java_cooldown_scales_damage() {
        let r = Rules::java();
        // An iron sword (speed 1.6) recharges in 12.5 ticks.
        assert_eq!(charge(&r, 0, 1.6), 0.04);
        assert_eq!(charge(&r, 12, 1.6), 1.0);
        let half = charge(&r, 6, 1.6);
        assert!((half - 0.52).abs() < 1e-6);
        let s = swing(&r, &SwingIn { scale: half, sword: false, ..input() });
        assert!((s.total - 6.0 * (0.2 + half * half * 0.8)).abs() < 1e-5);
        assert!(!s.full && !s.crit && !s.sweep);
        // Without the cooldown every swing is a full one.
        assert_eq!(charge(&Rules::bedrock(), 0, 1.6), 1.0);
    }

    #[test]
    fn the_indicator_fills_like_javas() {
        // An iron sword (speed 1.6) recharges in 12.5 ticks.
        assert_eq!(Meter::at(0, 1.6, true), Meter::Filling { columns: 0, rows: 0 });
        assert_eq!(Meter::at(6, 1.6, true), Meter::Filling { columns: 8, rows: 9 });
        assert_eq!(Meter::at(12, 1.6, true), Meter::Filling { columns: 16, rows: 18 });
        assert_eq!((Meter::at(13, 1.6, true), Meter::at(13, 1.6, false)), (Meter::Ready, Meter::Off));
        // A fist is ready after 5 ticks, which is too fast for the sword to say so.
        assert_eq!(Meter::at(5, 4.0, true), Meter::Off);
    }

    #[test]
    fn java_crits_sweeps_and_sprint_hits_exclude_each_other() {
        let r = Rules::java();
        let s = swing(&r, &input());
        assert!(s.sweep && !s.crit && !s.sprint_knock);
        assert_eq!(s.total, 6.0);
        let s = swing(&r, &SwingIn { falling: true, on_ground: false, enchant_bonus: 3.0, ..input() });
        assert!(s.crit && !s.sweep);
        assert_eq!(s.total, 6.0 * 1.5 + 3.0, "the critical bonus leaves Sharpness alone");
        let s = swing(&r, &SwingIn { falling: true, on_ground: false, sprinting: true, ..input() });
        assert!(!s.crit && s.sprint_knock, "sprinting: a knockback hit, no crit");
        let s = swing(&r, &SwingIn { falling: true, on_ground: false, scale: 0.8, ..input() });
        assert!(!s.crit, "not recharged: no crit");
        let s = swing(&r, &SwingIn { sprinting: true, ..input() });
        assert!(s.sprint_knock && !s.sweep);
        let s = swing(&r, &SwingIn { known_speed_sq: 0.28 * 0.28, ..input() });
        assert!(!s.sweep, "too fast to sweep");
        let s = swing(&r, &SwingIn { sword: false, ..input() });
        assert!(!s.sweep, "only swords sweep");
        assert_eq!(sweep_damage(0.5, 6.0, 0.0, 1.0), 4.0);
    }

    /// The numbers Mojang's Bedrock server gave (tools/bedrock_diff, pvp scenarios).
    #[test]
    fn bedrock_damage_matches_mojangs_server() {
        let r = Rules::bedrock();
        for (item, dmg) in [
            ("wooden_sword", 5.0),
            ("stone_sword", 6.0),
            ("copper_sword", 6.0),
            ("golden_sword", 5.0),
            ("iron_sword", 7.0),
            ("diamond_sword", 8.0),
            ("netherite_sword", 9.0),
            ("iron_axe", 6.0),
            ("wooden_axe", 4.0),
            ("netherite_axe", 8.0),
            ("iron_pickaxe", 5.0),
            ("iron_shovel", 4.0),
            ("iron_hoe", 5.0),
            ("wooden_hoe", 3.0),
            ("diamond_spear", 5.0),
            ("trident", 9.0),
            ("mace", 6.0),
        ] {
            assert_eq!(bedrock_attack_damage(item), Some(dmg), "{item}");
        }
        assert_eq!(bedrock_attack_damage("stick"), None);
        assert_eq!(bedrock_attack_damage("iron_ingot"), None);
        assert_eq!([1, 3, 5].map(|l| sharpness_bonus(Flavor::Bedrock, l)), [1.0, 3.0, 6.0]);
        assert_eq!([1, 3, 5].map(|l| sharpness_bonus(Flavor::Java, l)), [1.0, 2.0, 3.0]);
        // Iron sword: Java 6, Bedrock 7.
        let s = swing(&r, &input());
        assert_eq!(s.total, 7.0);
        assert!(!s.sweep, "no sweeping in Bedrock");
        // Falling: 10.5; sprinting too: still critical, and a sprint hit.
        let s = swing(&r, &SwingIn { falling: true, on_ground: false, ..input() });
        assert_eq!(s.total, 10.5);
        let s = swing(&r, &SwingIn { falling: true, on_ground: false, sprinting: true, ..input() });
        assert!(s.crit && s.sprint_knock);
        assert_eq!(s.total, 10.5);
        // Sharpness V, falling: (7 + 6) x 1.5.
        let s = swing(&r, &SwingIn { falling: true, on_ground: false, enchant_bonus: 6.0, ..input() });
        assert_eq!(s.total, 19.5);
    }

    #[test]
    fn bedrock_knockback_matches_mojangs_server() {
        // A standing player: the server holds it at gravity's -0.0784.
        let rest = Target { vel: [0.0, -0.0784, 0.0], on_ground: true, resistance: 0.0 };
        let south = [0.0, 1.0];
        let check = |v: [f64; 3], flat: f64, up: f64, what: &str| {
            assert!(near(v[0], 0.0) && near(v[2], flat) && near(v[1], up), "{what}: {v:?}, expected {flat} flat {up} up");
        };
        check(knockback_bedrock(&rest, south, false, 0), 0.4, 0.4, "plain");
        check(knockback_bedrock(&rest, south, true, 0), 0.6, 0.32, "sprint");
        check(knockback_bedrock(&rest, south, false, 1), 0.66, 0.338, "knockback 1");
        check(knockback_bedrock(&rest, south, false, 2), 1.12, 0.4, "knockback 2");
        check(knockback_bedrock(&rest, south, true, 1), 1.06, 0.4, "sprint + knockback 1");
        check(knockback_bedrock(&rest, south, true, 2), 1.52, 0.4, "sprint + knockback 2");
        // Netherite: 0.1 resistance a piece.
        let armoured = |n: f64| Target { resistance: 0.1 * n, ..rest };
        check(knockback_bedrock(&armoured(1.0), south, false, 0), 0.36, 0.3928, "one netherite piece");
        check(knockback_bedrock(&armoured(2.0), south, false, 0), 0.32, 0.3448, "two netherite pieces");
        check(knockback_bedrock(&armoured(4.0), south, false, 0), 0.24, 0.2488, "full netherite");
        check(knockback_bedrock(&armoured(2.0), south, true, 0), 0.48, 0.2684, "two pieces, sprint hit");
        // In the air the target is lifted as well (it was falling at 0.2277 and 0.3739).
        let air = |vy: f64| Target { vel: [0.0, vy, 0.0], on_ground: false, resistance: 0.0 };
        check(knockback_bedrock(&air(-0.2277), south, false, 0), 0.4, 0.3662, "falling slowly");
        check(knockback_bedrock(&air(-0.3739), south, false, 0), 0.4, 0.2931, "falling faster");
        // Walking into the hit takes half of that speed off the push.
        let walking = Target { vel: [0.0, -0.0784, -0.1148], on_ground: true, resistance: 0.0 };
        check(knockback_bedrock(&walking, south, false, 0), 0.3426, 0.4, "walking in");
        // From the side the push follows where the attacker stands, not where it looks.
        let d = unit(-1.5, 1.5, [1.0, 0.0]);
        let v = knockback_bedrock(&rest, d, false, 0);
        assert!(near(v[0], -0.2828) && near(v[2], 0.2828));
        check(shield_recoil_bedrock(&rest, south), 0.6, 0.4, "blocked by a shield");
    }

    #[test]
    fn java_knockback_like_vanilla() {
        let ground = Target { vel: [0.0; 3], on_ground: true, resistance: 0.0 };
        let north = [0.0, -1.0]; // where the attacker is
        // Default push: 0.4 away and 0.4 up from the ground.
        let hit = knock_java(&ground, ground.vel, 0.4, north);
        assert_eq!(hit, [0.0, 0.4, 0.4]);
        // A sprint hit adds half a block a tick along the attacker's look, on half of the first.
        assert_eq!(knock_java(&ground, hit, 0.5, north), [0.0, 0.4, 0.7]);
        // Somebody standing is pulled down at 0.0784, which takes its half off the lift.
        let v = knock_java(&ground, [0.0, -0.0784, 0.0], 0.4, north);
        assert!((v[1] - 0.3608).abs() < 1e-9);
        // In the air only the flat part changes; what a jump left behind stays.
        let air = Target { vel: [0.0, 0.3, 0.0], on_ground: false, resistance: 0.0 };
        assert_eq!(knock_java(&air, air.vel, 0.4, north), [0.0, 0.3, 0.4]);
        // Full resistance: nothing.
        let heavy = Target { resistance: 1.0, ..ground };
        assert_eq!(knock_java(&heavy, heavy.vel, 1.0, north), [0.0; 3]);
    }

    #[test]
    fn the_meter_fills_in_ten_steps() {
        assert_eq!(meter_step(0.0), 0);
        assert_eq!(meter_step(0.55), 5);
        assert_eq!(meter_step(1.0), 10);
        let t = meter_text(3);
        assert_eq!(t.chars().filter(|c| *c == '\u{2d9}').count(), 10);
        assert!(t.starts_with("\u{a7}8\u{2d9}\u{2d9}\u{2d9}\u{a7}7"));
    }
}
