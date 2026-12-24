//! What plugins put on a Java player's screen that the game has no packet of its own for.

use super::Play;
use crate::game::ItemStack;
use crate::game::advancement::{Advancement, Display, Frame, Tree};
use crate::game::command_out::CmdEvent;
use crate::text::Text;
use std::sync::Arc;

/// The advancement a toast is shown as. The client knows it only between two packets.
pub(super) const TOAST: &str = "flint:toast";
const SHOWN: &str = "shown";

impl Play {
    /// A toast. The only toast a server can make the Java client show is the one for an
    /// advancement the player just made. So the player is told of an advancement with
    /// this text and picture and that it is done, and right after that it is gone again:
    /// the toast stays (it keeps what it shows), and the advancement screen never has it.
    ///
    /// The client heads one line of text with what kind of advancement it is; with more lines
    /// that heading shows first and the text takes its place.
    pub(super) fn toast(&mut self, title: &str, message: &str, icon: &ItemStack) {
        let text = if message.is_empty() { title.to_string() } else { format!("{title}\n{message}") };
        // (Under a heading of its own, if the pack has it: `plugin::toasts`.)
        let frame = if self.has_toast_heading() { Frame::Goal } else { Frame::Task };
        self.show_toast(Text::plain(&text), icon.clone(), frame);
    }

    /// The client says something else over the toast of a goal than vanilla's.
    pub(super) fn has_toast_heading(&self) -> bool {
        self.has_pack && crate::plugin::content::get().is_some_and(|c| c.toasts)
    }

    /// One that is made and forgotten.
    pub(super) fn show_toast(&mut self, title: Text, icon: ItemStack, frame: Frame) {
        let display = Display {
            icon,
            title,
            description: Text::plain(""),
            background: None,
            frame,
            show_toast: true,
            announce: false,
            hidden: false,
        };
        let shown = Advancement {
            id: TOAST.into(),
            parent: None,
            children: Vec::new(),
            display: Some(Box::new(display)),
            criteria: vec![SHOWN.into()],
            requirements: vec![vec![0]],
            first: 0,
            rewards: Default::default(),
            telemetry: false,
            x: 0.0,
            y: 0.0,
        };
        let tree = Arc::new(Tree { list: vec![shown], by_id: Default::default(), criteria: 1 });
        let done = vec![(0, vec![Some(0)])];
        self.cmd_event(&CmdEvent::Advancements { reset: false, tree: tree.clone(), added: vec![0], removed: Vec::new(), progress: done, show: true });
        self.cmd_event(&CmdEvent::Advancements { reset: false, tree, added: Vec::new(), removed: vec![TOAST.into()], progress: Vec::new(), show: false });
    }
}
