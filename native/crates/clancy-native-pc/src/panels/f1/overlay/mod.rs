//! The menu as pixels: how it is painted ([`card`]), and what is to be painted now.
pub(crate) mod card;
pub(in crate::panels) mod dfont;

use std::sync::atomic::{AtomicU64, Ordering::*};
use std::sync::{Arc, Mutex, PoisonError};

use crate::panels::Pane;

/// Paints the menu for a picture of that size.
pub(crate) type Painter = Arc<dyn Fn(u32, u32) -> Pane + Send + Sync>;

static PAINTER: Mutex<Option<Painter>> = Mutex::new(None);
/// Another painter than before was given, or none.
static CHANGED: AtomicU64 = AtomicU64::new(0);

fn painter() -> std::sync::MutexGuard<'static, Option<Painter>> {
    PAINTER.lock().unwrap_or_else(PoisonError::into_inner)
}

/// `new` paints the menu from now on.
pub(crate) fn show_painted(new: Painter) {
    *painter() = Some(new);
    CHANGED.fetch_add(1, Release);
}

/// There is no menu from now on.
pub(crate) fn hide() {
    *painter() = None;
    CHANGED.fetch_add(1, Release);
}

/// A number that is another one whenever there is something else to paint.
pub(crate) fn changed() -> u64 {
    CHANGED.load(Acquire)
}

/// The menu for a picture of that size, if it is open.
pub(crate) fn painted(output: (u32, u32)) -> Option<Pane> {
    let paint = painter().clone()?;
    Some(paint(output.0, output.1))
}
