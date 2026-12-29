//! What each paint of a scene is by day and by night: the page's token, and the design system's value
//! or the recording's own after it.

use std::convert::Infallible;

use escapement_tickwave_view::overlay::{self, TraceColour};
use escapement_tickwave_view::roles::{self, Host, LookColour};

use crate::scene::{self, OverlaidColour, Paint, Scene, Trace};
use crate::{Background, tokens};

/// A paint's value on a face: the page's tokens it takes, the first a page sets winning, and the
/// colour where it sets none. The SVG writes it as nested `var()`s; a raster takes the colour.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Value {
    tokens: Vec<String>,
    pub colour: String,
}

impl Value {
    fn of(colour: String) -> Self {
        Value {
            tokens: vec![],
            colour,
        }
    }

    /// The same, under the page's token `name`, which a page that sets it takes first.
    fn under(mut self, name: String) -> Self {
        self.tokens.insert(0, name);
        self
    }

    pub fn css(&self) -> String {
        (self.tokens.iter().rev()).fold(self.colour.clone(), |inner, t| {
            format!("var(--{t},{inner})")
        })
    }
}

/// A colour under no token.
fn hex([r, g, b]: [u8; 3]) -> Value {
    Value::of(format!("#{r:02x}{g:02x}{b:02x}"))
}

/// A role's value: the page's token, else the design system's value on the face.
fn role(name: &str, night: bool) -> Value {
    debug_assert!(scene::ROLES.contains(&name), "{name} is not in ROLES");
    let pair = tokens::role(name).unwrap_or_else(|| panic!("a role tokens.css gives: {name}"));
    let value = if night { &pair.night } else { &pair.day };
    Value::of(value.clone()).under(name.to_owned())
}

/// Series `name`'s value on a face: the page's token, else the design system's value of it, as a
/// role's falls back on its, else `own` where tokens.css gives the series none.
fn series(name: &str, own: Value, night: bool) -> Value {
    let token = format!("series-{name}");
    let value = match tokens::role(&token) {
        Some(pair) => Value::of((if night { &pair.night } else { &pair.day }).clone()),
        None => own,
    };
    value.under(token)
}

/// The trace's value on a face, as web/src/palette.ts resolves it on a page with the design
/// system's tokens: the series (`series`), else the stored colour, else ink.
fn trace(t: &Trace, night: bool) -> Value {
    let own = match &t.stored {
        Some((day, n)) => Value::of((if night { n } else { day }).clone()),
        None => role("ink", night),
    };
    match &t.series {
        Some(name) => series(name, own, night),
        None => own,
    }
}

/// An overlaid trace's value on a face, as web/src/render/overlay.ts's `traceColour` takes it: its
/// series where it names one (`series`), else its own colour, else its place's, the first the
/// trace's as a channel's row has it and every later one the second ink.
fn overlaid(l: &OverlaidColour, t: &Trace, night: bool) -> Value {
    let own = match overlay::colour::<Infallible>(None, l.own.as_ref(), l.place, night) {
        TraceColour::Stored(rgb) => hex(rgb),
        TraceColour::Trace => trace(t, night),
        TraceColour::Ink2 => role("ink-2", night),
        TraceColour::Series(never) => match never {},
    };
    match &l.series {
        Some(name) => series(name, own, night),
        None => own,
    }
}

/// Decoder role `k` of `scene.roles` on a face, as web/src/roles.ts's `roleLook` takes its colour:
/// the page's `--tickwave-role-<name>`, else the colour the sidecar declares, else its place's,
/// the first role the trace's and every later one ink.
fn driver(scene: &Scene, k: usize, night: bool) -> Value {
    let name = &scene.roles[k].name;
    let look = roles::look::<Infallible>(&scene.roles, name, Host::default(), night);
    let own = match look.map(|l| l.colour) {
        Some(LookColour::Stored(rgb)) => hex(rgb),
        Some(LookColour::Trace) => trace(&scene.trace, night),
        Some(LookColour::Ink) | None => role("ink", night),
        Some(LookColour::Host(never)) => match never {},
    };
    // A name a custom property can't carry takes no page token.
    match name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        true => own.under(format!("tickwave-role-{name}")),
        false => own,
    }
}

/// `paint`'s value in `scene`.
pub(crate) fn value(paint: Paint, scene: &Scene, night: bool) -> Value {
    match (paint, scene.background) {
        (Paint::Role("surface"), Background::Colour(rgb)) => hex(rgb),
        (Paint::Role(name), _) => role(name, night),
        (Paint::Trace, _) => trace(&scene.trace, night),
        (Paint::Overlaid(k), _) => overlaid(&scene.overlaid[k], &scene.trace, night),
        (Paint::Driver(k), _) => driver(scene, k, night),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trace_takes_the_series_then_the_design_systems_value_of_it_then_the_stored_colour_then_ink()
     {
        let stored = Some(("#d9480f".into(), "#ff8a50".into()));
        let both = Trace {
            series: Some("verge".into()),
            stored: stored.clone(),
        };
        assert_eq!(trace(&both, false).css(), "var(--series-verge,#0f8a6c)");
        assert_eq!(trace(&both, true).css(), "var(--series-verge,#1aa384)");
        assert_eq!(trace(&both, true).colour, "#1aa384");
        // A series tokens.css doesn't give falls back on the stored colour.
        let unknown = Trace {
            series: Some("nope".into()),
            stored,
        };
        assert_eq!(trace(&unknown, false).css(), "var(--series-nope,#d9480f)");
        assert_eq!(trace(&unknown, true).colour, "#ff8a50");
        let none = Trace::default();
        assert_eq!(trace(&none, false).css(), "var(--ink,#11171d)");
        assert_eq!(trace(&none, true).css(), "var(--ink,#e6ebee)");
        assert_eq!(trace(&none, true).colour, "#e6ebee");
    }
}
