//! Console output that never panics.
//!
//! `println!` and `eprintln!` panic when the write fails: the launcher
//! closed its end of the pipe, or the redirected log sits on a disk that
//! has filled up. Most of the layer's lines are written from hooks the
//! title calls, and those cannot unwind, so such a panic aborted the whole
//! run. Losing one console line is better than losing the run: a line that
//! cannot be written is dropped here.
//!
//! The crates that run inside the title's process shadow `println!` and
//! `eprintln!` (and, for the crash report, `eprint!`) at their roots with
//! macros over [`stdout`], [`stderr`] and [`stderr_text`], so every call
//! site goes through this module unchanged. Crates that do not depend on
//! this one write the same macro over `writeln!` themselves.

use std::fmt::Arguments;
use std::io::Write;

/// Writes `args` and a line end to `to`, dropping any failure. Formatted
/// straight into the writer, as `println!` does: callers pass a locked
/// stream, so lines from two threads do not interleave.
pub fn line(to: &mut impl Write, args: Arguments<'_>) {
    let _ = to.write_fmt(format_args!("{args}\n"));
}

/// Writes `args` to `to` with no line end, dropping any failure.
pub fn text(to: &mut impl Write, args: Arguments<'_>) {
    let _ = to.write_fmt(args);
}

/// `println!` without the panic on a failed write.
pub fn stdout(args: Arguments<'_>) {
    line(&mut std::io::stdout().lock(), args);
}

/// `eprintln!` without the panic on a failed write.
pub fn stderr(args: Arguments<'_>) {
    line(&mut std::io::stderr().lock(), args);
}

/// `eprint!` without the panic on a failed write.
pub fn stderr_text(args: Arguments<'_>) {
    text(&mut std::io::stderr().lock(), args);
}

#[cfg(test)]
mod tests {
    use super::{line, text};
    use std::io::{Error, ErrorKind, Write};

    /// Stands for a pipe with no reader left, or a file on a full disk.
    struct Broken;

    impl Write for Broken {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(Error::new(ErrorKind::BrokenPipe, "the pipe is being closed"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Err(Error::new(ErrorKind::BrokenPipe, "the pipe is being closed"))
        }
    }

    #[test]
    fn a_write_that_fails_is_dropped_without_a_panic() {
        // What `println!` does on such a writer: it panics.
        assert!(std::panic::catch_unwind(|| writeln!(Broken, "menu: {}", 1).unwrap()).is_err());
        line(&mut Broken, format_args!("menu: {}", 1));
        text(&mut Broken, format_args!("exception {:#x}", 0xc000_0005u32));
    }

    #[test]
    fn lines_end_with_a_line_end_and_text_does_not() {
        let mut to = Vec::new();
        line(&mut to, format_args!("console {}", "Series X"));
        line(&mut to, format_args!(""));
        text(&mut to, format_args!("  #{:<2} {}", 0, "clancy.exe+0x10"));
        assert_eq!(String::from_utf8(to).unwrap(), "console Series X\n\n  #0  clancy.exe+0x10");
    }
}
