//! Thread-local settings of a translation, each set for the length of a call
//! and put back however the call ends: a compile worker that catches a panic
//! in a translation goes on translating on the same thread, and a setting
//! left on by the unwound one would change every program it translates next.

use std::cell::Cell;
use std::thread::LocalKey;

/// Puts its cell's earlier value back when dropped (an unwind included).
struct PutBack<T: Copy + 'static> {
    cell: &'static LocalKey<Cell<T>>,
    earlier: T,
}

impl<T: Copy + 'static> Drop for PutBack<T> {
    fn drop(&mut self) {
        self.cell.set(self.earlier);
    }
}

/// Runs `f` with `key` set to `value` on this thread, then puts back what
/// it held before, also when `f` unwinds.
pub(crate) fn with<T: Copy + 'static, R>(key: &'static LocalKey<Cell<T>>, value: T, f: impl FnOnce() -> R) -> R {
    let _put_back = PutBack { cell: key, earlier: key.replace(value) };
    f()
}

#[cfg(test)]
mod tests {
    use super::with;
    use std::cell::Cell;

    thread_local! {
        static ON: Cell<bool> = const { Cell::new(false) };
    }

    #[test]
    fn a_setting_is_put_back_after_a_panic() {
        assert!(std::panic::catch_unwind(|| with(&ON, true, || panic!("unwinds"))).is_err());
        assert!(!ON.get());
    }

    #[test]
    fn an_inner_setting_puts_back_the_outer_one() {
        with(&ON, true, || {
            assert!(std::panic::catch_unwind(|| with(&ON, false, || panic!("unwinds"))).is_err());
            assert!(ON.get());
            assert_eq!(with(&ON, false, || ON.get()), false);
            assert!(ON.get());
        });
        assert!(!ON.get());
    }
}
