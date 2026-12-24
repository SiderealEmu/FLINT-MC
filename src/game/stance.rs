//! A player's stance: holding sneak, sprinting, swimming and its pose (vanilla
//! `Player.updatePlayerPose` and `Entity.updateSwimming`, worked out in sim/stance.rs).
//! Other players see it; the box and the eyes follow the pose.

/// Java `Pose` ids.
pub mod pose {
    pub const STANDING: u8 = 0;
    pub const FALL_FLYING: u8 = 1;
    pub const SLEEPING: u8 = 2;
    pub const SWIMMING: u8 = 3;
    pub const SPIN_ATTACK: u8 = 4;
    pub const CROUCHING: u8 = 5;
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Stance {
    /// The sneak key is down (shared flag 1, also while flying).
    pub crouching: bool,
    /// Shared flag 3.
    pub sprinting: bool,
    /// Swimming (shared flag 4): sprinting in water.
    pub swimming: bool,
    /// The pose (`pose` ids): crouching, swimming (also crawling out of water), gliding...
    pub pose: u8,
    /// Moving (Bedrock's flag 34, which Mojang's server sets while a player's steps are
    /// more than a hundredth of a block; Java has no such flag).
    pub moving: bool,
}

impl Stance {
    /// The Java shared flags this sets.
    pub fn java_flags(&self) -> u8 {
        (self.crouching as u8) << 1 | (self.sprinting as u8) << 3 | (self.swimming as u8) << 4
    }

    /// In the swimming pose out of water: crawling (Bedrock has a flag of its own for it).
    pub fn crawling(&self) -> bool {
        self.pose == pose::SWIMMING && !self.swimming
    }
}

/// A player's box height in a pose (`Avatar.POSES`, whose numbers are floats).
pub fn height(p: u8) -> f64 {
    let h: f32 = match p {
        pose::CROUCHING => 1.5,
        pose::SWIMMING | pose::FALL_FLYING | pose::SPIN_ATTACK => 0.6,
        pose::SLEEPING => 0.2,
        _ => 1.8,
    };
    h as f64
}

/// A player's box width in a pose.
pub fn width(p: u8) -> f64 {
    (if p == pose::SLEEPING { 0.2_f32 } else { 0.6 }) as f64
}

/// How high a player's eyes are in a pose.
pub fn eye_height(p: u8) -> f64 {
    let h: f32 = match p {
        pose::CROUCHING => 1.27,
        pose::SWIMMING | pose::FALL_FLYING | pose::SPIN_ATTACK => 0.4,
        pose::SLEEPING => 0.2,
        _ => 1.62,
    };
    h as f64
}
