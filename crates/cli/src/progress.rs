use std::cell::RefCell;
use std::sync::Arc;

use escapement_tickwave_import::convert::{Pass, Progress, Step};
use indicatif::ProgressStyle;
use tracing::info_span;
use tracing::span::EnteredSpan;
use tracing_indicatif::span_ext::IndicatifSpanExt;

/// Draws each pass as a span with a bar, and logs inside it.
#[derive(Default)]
pub struct Bars {
    entered: RefCell<Option<EnteredSpan>>,
}

impl Progress for Bars {
    fn start(&self, pass: Pass<'_>, total: u64) -> Step {
        let span = match pass {
            Pass::Check => info_span!("check"),
            Pass::Codes(channel) => info_span!("codes", channel = %channel),
            Pass::Encode => info_span!("encode"),
            Pass::Bundle => info_span!("putting its notes in"),
            Pass::Verify => info_span!("verify"),
        };
        let shows = match total {
            0 => "{span_name} {spinner} {elapsed}",
            _ => "{span_name} {wide_bar} {pos}/{len} {per_sec} {eta}",
        };
        span.pb_set_style(&ProgressStyle::with_template(shows).expect("a fixed template"));
        span.pb_set_length(total);
        *self.entered.borrow_mut() = Some(span.clone().entered());
        Arc::new(move |n| span.pb_inc(n))
    }

    fn end(&self, _: Pass<'_>) {
        self.entered.borrow_mut().take();
    }
}
