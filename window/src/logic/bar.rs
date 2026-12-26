//! The buttons at the right of the path: which there are and in what order. They are moved by dragging, taken off by dragging
//! them away, and any action comes from the list on Ctrl+K, dragged too or with Ctrl+B.

use files_core::arranged::{BAR, VIEW};
use files_core::views::Kind;
use mochi_ui::edit::Modifiers;

use super::{Action, At, DRAG, State, Target};

/// More would leave no room for the path.
const MOST: usize = 10;

/// A button on the bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    /// Shows the folder in the next way.
    View,
    Does(Action),
}

/// A button, or an action in the list, held by the pointer.
#[derive(Clone, Debug)]
pub struct Hand {
    pub tool: Tool,
    /// It is in the list of actions and not on the bar.
    pub listed: bool,
    from: (f32, f32),
    pub at: (f32, f32),
    pub moved: bool,
    /// Before which button it would go, were it let go of here, or None for the last; nothing when that is not on the bar.
    pub slot: Option<Option<Tool>>,
}

impl Tool {
    fn name(self) -> &'static str {
        match self {
            Self::View => VIEW,
            Self::Does(action) => action.name(),
        }
    }

    fn of_name(name: &str) -> Option<Self> {
        if name == VIEW { Some(Self::View) } else { Action::of_name(name).map(Self::Does) }
    }

    pub fn target(self) -> Target {
        match self {
            Self::View => Target::Kind,
            Self::Does(Action::Find) => Target::Search,
            Self::Does(Action::Split) => Target::Split,
            Self::Does(action) => Target::Tool(action),
        }
    }

    pub fn of_target(target: &Target) -> Option<Self> {
        Some(match target {
            Target::Kind => Self::View,
            Target::Search => Self::Does(Action::Find),
            Target::Split => Self::Does(Action::Split),
            Target::Tool(action) => Self::Does(*action),
            _ => return None,
        })
    }
}

impl State {
    /// The buttons from left to right.
    pub fn tools(&self) -> Vec<Tool> {
        self.tabs.tools.clone().unwrap_or_else(|| BAR.into_iter().filter_map(Tool::of_name).collect())
    }

    pub(super) fn tool_names(&self) -> Option<Vec<String>> {
        Some(self.tabs.tools.as_ref()?.iter().map(|tool| tool.name().into()).collect())
    }

    pub(super) fn set_tools(&mut self, names: Option<Vec<String>>) {
        self.tabs.tools = names.map(|names| names.iter().filter_map(|name| Tool::of_name(name)).collect());
    }

    /// Whether the button does something now.
    pub fn may(&self, tool: Tool) -> bool {
        if let Tool::Does(action) = tool { self.can(action) } else { true }
    }

    /// What it does, in words.
    pub fn tool_words(&self, tool: Tool) -> String {
        match tool {
            Tool::Does(action) => self.action_words(action),
            Tool::View => match self.next_kind() {
                Kind::Grid => "Show as a grid",
                Kind::Columns => "Show in columns",
                Kind::Details => "Show as rows",
            }
            .into(),
        }
    }

    /// Puts it before that button, or last. It is on the bar only once.
    fn put_tool(&mut self, tool: Tool, before: Option<Tool>) {
        let mut tools = self.tools();
        if before == Some(tool) {
            return;
        }
        let new = !tools.contains(&tool);
        if new && tools.len() == MOST {
            self.notice = Some(format!("There are {MOST} buttons on the bar. Take one off first"));
            return;
        }
        tools.retain(|known| *known != tool);
        let at = before.and_then(|before| tools.iter().position(|known| *known == before));
        tools.insert(at.unwrap_or(tools.len()), tool);
        self.tabs.tools = Some(tools);
    }

    pub(super) fn take_off(&mut self, tool: Tool) {
        let mut tools = self.tools();
        tools.retain(|known| *known != tool);
        self.tabs.tools = Some(tools);
        let words = match tool {
            // It is in no list, since what it does has three names there.
            Tool::View => "The button is off the bar. A right click on another brings the usual ones back".into(),
            Tool::Does(action) => {
                format!(
                    "\"{}\" is off the bar. Ctrl+B on it in the list on Ctrl+K brings it back",
                    self.action_words(action)
                )
            }
        };
        self.did(words);
    }

    /// Puts the action with the keyboard in the list first on the bar, or takes it off.
    pub(super) fn turn_tool(&mut self) {
        let Some(action) = self.action_on().filter(|action| *action != Action::All) else { return };
        let tool = Tool::Does(action);
        if self.tools().contains(&tool) {
            return self.take_off(tool);
        }
        self.put_tool(tool, self.tools().first().copied());
        if self.notice.is_none() {
            self.did(format!("\"{}\" is on the bar", self.action_words(action)));
        }
    }

    /// The left button came down at `at` on a button of the bar or on an action in the whole list, which does what it does
    /// once that is up again. False for anything else.
    pub fn hold_tool(&mut self, target: &Target, at: (f32, f32), clicks: u8, held: Modifiers) -> bool {
        let asked = self.tabs.taken.is_some() || self.question.is_some() || self.many.is_some();
        if asked || clicks > 1 || held != Modifiers::default() {
            return false;
        }
        let whole = self.actions().is_some_and(|actions| actions.at == At::Middle);
        let (tool, listed) = match target {
            Target::Act(action) if whole => (Tool::Does(*action), true),
            // The field in which files are looked for.
            Target::Search if self.search.is_some() => return false,
            target => match Tool::of_target(target) {
                Some(tool) => (tool, false),
                None => return false,
            },
        };
        self.hand = Some(Hand { tool, listed, from: at, at, moved: false, slot: None });
        true
    }

    /// The pointer moved to `at` while it holds a button, over the place for one before `slot`. Whether that shows.
    pub fn drag_tool(&mut self, at: (f32, f32), slot: Option<Option<Tool>>) -> bool {
        let Some(hand) = &mut self.hand else { return false };
        (hand.at, hand.slot) = (at, slot);
        if !hand.moved && (at.0 - hand.from.0).abs().max((at.1 - hand.from.1).abs()) >= DRAG {
            hand.moved = true;
            // The bar is under them.
            (self.menu, self.picking, self.notice) = (None, None, None);
            self.end_naming();
        }
        self.hand.as_ref().is_some_and(|hand| hand.moved)
    }

    /// The button is up: what was held goes where it was dragged. Gives what was only clicked.
    pub fn drop_tool(&mut self) -> Option<Target> {
        let Hand { tool, listed, moved, slot, .. } = self.hand.take()?;
        match slot {
            _ if !moved => {
                return Some(match tool {
                    Tool::Does(action) if listed => Target::Act(action),
                    tool => tool.target(),
                });
            }
            Some(before) => self.put_tool(tool, before),
            None if !listed => self.take_off(tool),
            None => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::{Ask, vk};
    use files_core::arranged::Arranged;
    use files_core::entry::Entry;

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };
    const TERMINAL: Tool = Tool::Does(Action::Terminal);
    const FIND: Tool = Tool::Does(Action::Find);

    fn state() -> State {
        let mut state = State::new(r"C:\work".into());
        state.listed(Ok(vec![Entry::new("a.txt".into(), false, 0, 0, false)]));
        state
    }

    fn names(state: &State) -> String {
        state.tools().into_iter().map(Tool::name).collect::<Vec<_>>().join(" ")
    }

    fn drag(state: &mut State, target: &Target, slot: Option<Option<Tool>>) -> Option<Target> {
        assert!(state.hold_tool(target, (500.0, 60.0), 1, NONE) && state.is_held());
        state.drag_tool((400.0, 60.0), slot);
        state.drop_tool()
    }

    #[test]
    fn buttons_are_dragged_about_away_and_out_of_the_list() {
        let mut s = state();
        assert!(names(&s) == "find view split" && s.arranged().is_usual());
        assert_eq!(drag(&mut s, &Target::Kind, Some(Some(FIND))), None);
        assert_eq!(names(&s), "view find split");
        drag(&mut s, &Target::Split, None);
        assert_eq!(names(&s), "view find");
        s.key(vk::K, CTRL);
        drag(&mut s, &Target::Act(Action::Terminal), None);
        assert!(names(&s) == "view find" && s.menu.is_none(), "let go of beside the bar");
        s.key(vk::K, CTRL);
        drag(&mut s, &Target::Act(Action::Terminal), Some(None));
        assert_eq!(names(&s), "view find terminal");
        assert!(s.hold_tool(&Target::Kind, (0.0, 0.0), 1, NONE));
        s.drag_tool((90.0, 0.0), None);
        s.key(vk::ESCAPE, NONE);
        assert!(!s.is_held() && s.drop_tool().is_none() && names(&s) == "view find terminal", "given up");
        let kept = Arranged::read(&s.arranged().write()).unwrap();
        let mut other = state();
        other.set_arranged(kept);
        assert_eq!(names(&other), "view find terminal");
    }

    #[test]
    fn a_click_does_what_it_did() {
        let mut s = state();
        s.tabs.tools = Some(vec![TERMINAL]);
        assert!(s.hold_tool(&Target::Tool(Action::Terminal), (0.0, 0.0), 1, NONE));
        s.drag_tool((2.0, 1.0), None);
        let target = s.drop_tool().unwrap();
        assert_eq!(s.press(&target, 1, NONE), Some(Ask::Terminal(r"C:\work".into())));
        assert_eq!(s.press(&Target::Tool(Action::Paste), 1, NONE), Some(Ask::Paste(r"C:\work".into())));
        s.archived = true;
        assert!(!s.may(TERMINAL) && s.press(&target, 1, NONE).is_none());
        assert!(!s.hold_tool(&target, (0.0, 0.0), 2, NONE), "the second of two clicks");
    }

    #[test]
    fn the_keyboard_puts_them_there_and_takes_them_off() {
        let mut s = state();
        s.key(vk::K, CTRL);
        s.put_on_action(Action::Terminal);
        s.key(vk::B, CTRL);
        assert!(names(&s) == "terminal find view split" && s.actions().is_some());
        s.put_on_action(Action::Find);
        s.key(vk::B, CTRL);
        assert_eq!(names(&s), "terminal view split");
        s.key(vk::ESCAPE, NONE);
        s.press_right(Some(&Target::Tool(Action::Terminal)));
        s.key(vk::ENTER, NONE);
        assert_eq!(names(&s), "view split");
        s.act(Action::Tidy);
        assert!(names(&s) == "find view split" && s.arranged().is_usual());
        s.tabs.tools = Some(vec![TERMINAL; MOST]);
        s.put_tool(FIND, None);
        assert!(s.notice.is_some() && s.tools().len() == MOST);
    }
}
