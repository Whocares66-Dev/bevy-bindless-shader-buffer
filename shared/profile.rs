//! Optional per-system CPU time breakdown (`--features profile`).
//!
//! A `tracing` layer sums the time spent in every `system` span, keyed by
//! system name, and `report` prints the most expensive ones per frame.

use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

use bevy::log::BoxedLayer;
use tracing::{
    Subscriber,
    field::{Field, Visit},
    span::{Attributes, Id},
};
use tracing_subscriber::{Layer, layer::Context, registry::LookupSpan};

fn totals() -> &'static Mutex<HashMap<String, Duration>> {
    static TOTALS: OnceLock<Mutex<HashMap<String, Duration>>> = OnceLock::new();
    TOTALS.get_or_init(Default::default)
}

/// Discards everything recorded so far (call at the end of warmup).
pub fn reset() {
    totals().lock().unwrap().clear();
}

/// Prints the `top` systems by mean CPU time per frame.
pub fn report(frames: usize, top: usize) {
    let totals = totals().lock().unwrap();
    let mut rows: Vec<_> = totals.iter().collect();
    rows.sort_by(|a, b| b.1.cmp(a.1));
    println!("  top systems by CPU time (µs/frame):");
    for (name, total) in rows.into_iter().take(top) {
        let us = total.as_secs_f64() * 1e6 / frames as f64;
        println!("    {us:>9.1}  {name}");
    }
}

struct Name(String);
struct Entered(Instant);

struct NameVisitor(Option<String>);

impl Visit for NameVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "name" {
            self.0 = Some(format!("{value:?}").trim_matches('"').to_owned());
        }
    }
}

struct SystemTimingLayer;

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for SystemTimingLayer {
    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        if attrs.metadata().name() != "system" {
            return;
        }
        let mut name = NameVisitor(None);
        attrs.record(&mut name);
        if let (Some(name), Some(span)) = (name.0, ctx.span(id)) {
            span.extensions_mut().insert(Name(name));
        }
    }

    fn on_enter(&self, id: &Id, ctx: Context<'_, S>) {
        if let Some(span) = ctx.span(id) {
            let mut ext = span.extensions_mut();
            if ext.get_mut::<Name>().is_some() {
                ext.replace(Entered(Instant::now()));
            }
        }
    }

    fn on_exit(&self, id: &Id, ctx: Context<'_, S>) {
        let now = Instant::now();
        let Some(span) = ctx.span(id) else { return };
        let ext = span.extensions();
        if let (Some(Name(name)), Some(Entered(start))) = (ext.get(), ext.get()) {
            let mut totals = totals().lock().unwrap();
            *totals.entry(name.clone()).or_default() += now - *start;
        }
    }
}

pub fn layer() -> Option<BoxedLayer> {
    Some(Box::new(SystemTimingLayer))
}
