//! Where notes lie while the channels they're on are moved and aligned.

use escapement_tickwave_view::{ChannelInfo, alike, moved_with};

use crate::state::ShapeState;

/// Where a shape has the notes of its recording lie (`ShapeState::note_moves`), as Save writes them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NoteMoves {
    /// Every channel, or none where each note lies where the recording has it.
    channels: Vec<Channel>,
    /// Each group's alignment, and by how much longer its ticks are than the recording has them.
    groups: Vec<(i64, f64)>,
}

#[derive(Clone, Debug, PartialEq)]
struct Channel {
    name: String,
    /// Its own move, and with its group's alignment.
    own: i64,
    whole: i64,
    group: Option<usize>,
    left_out: bool,
}

impl ShapeState {
    /// Where the notes of the recording shown lie, whose channels are `channels`.
    pub fn note_moves(&self, channels: &[ChannelInfo]) -> NoteMoves {
        NoteMoves::of_shape(self, channels)
    }
}

impl NoteMoves {
    fn of_shape(shape: &ShapeState, channels: &[ChannelInfo]) -> Self {
        if shape.moves().is_empty() && shape.is_read() {
            return Self::default();
        }
        let of = |(c, info): (usize, &ChannelInfo)| Channel {
            name: info.name.clone(),
            own: shape.offset(c),
            whole: shape.moved(c),
            group: shape.group_of(c),
            left_out: shape.is_left_out(c),
        };
        let groups = 0..shape.groups().len();
        Self {
            channels: channels.iter().enumerate().map(of).collect(),
            groups: groups
                .map(|g| (shape.align(g), shape.longer_by(Some(g))))
                .collect(),
        }
    }

    /// Where `Recording::moved` by `moves` has them.
    pub(crate) fn as_read(moves: &[(usize, i64)], channels: &[ChannelInfo]) -> Self {
        let by = |c: usize| moves.iter().find(|m| m.0 == c).map_or(0, |m| m.1);
        let of = |(c, info): (usize, &ChannelInfo)| Channel {
            name: info.name.clone(),
            own: by(c),
            whole: by(c),
            group: None,
            left_out: false,
        };
        let channels = channels.iter().enumerate().filter(|_| !moves.is_empty());
        Self {
            channels: channels.map(of).collect(),
            groups: Vec::new(),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.channels.is_empty()
    }

    /// The ticks a note on `channels`, none for all of them, that measures `measure` is moved by.
    pub fn of(&self, channels: &[String], measure: Option<&str>) -> i64 {
        self.goes(channels, measure).0
    }

    /// `of`, and by how much longer its ticks are than the recording has them. A note goes with the
    /// group of its channels that are taken, and by their own moves where those are alike. One on none
    /// that is taken goes as if they were.
    pub(crate) fn goes(&self, channels: &[String], measure: Option<&str>) -> (i64, f64) {
        let measured = |c: &&Channel| measure == Some(c.name.as_str());
        let on = |c: &&Channel| channels.is_empty() || channels.contains(&c.name) || measured(c);
        let taken = self.channels.iter().filter(on).any(|c| !c.left_out);
        let on = || (self.channels.iter().filter(on)).filter(|c| !(taken && c.left_out));
        let Some(by) = on().find(measured).or_else(|| on().next()) else {
            return (0, 0.0);
        };
        let go = |of: fn(&Channel) -> i64| {
            let named = |name: &str| on().find(|c| c.name == name).map(of);
            moved_with(&[], measure, named, alike(on().map(of))).unwrap_or(0)
        };
        match by.group.filter(|_| on().all(|c| c.group == by.group)) {
            Some(group) => {
                let (align, longer) = self.groups[group];
                (align.saturating_add(go(|c| c.own)), longer)
            }
            None => (go(|c| c.whole), 0.0),
        }
    }
}
