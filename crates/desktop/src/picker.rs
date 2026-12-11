//! File dialogs the window keeps drawing behind.
//!
//! Call these on the window's thread: macOS shows a dialog only from there, and each dialog is
//! created where it is called. The wait for the user's answer is a [`Pending`] of its own.

use std::io;
use std::path::PathBuf;

use egui::Context;
use rfd::AsyncFileDialog;

use crate::Pending;

/// The file the user picks in `dialog`, or `None` where they cancel it.
pub fn pick_file(ctx: &Context, dialog: AsyncFileDialog) -> io::Result<Pending<Option<PathBuf>>> {
    answered(ctx, dialog.pick_file(), |file| file.path().to_owned())
}

/// Where the user saves in `dialog`, or `None` where they cancel it.
pub fn save_file(ctx: &Context, dialog: AsyncFileDialog) -> io::Result<Pending<Option<PathBuf>>> {
    answered(ctx, dialog.save_file(), |file| file.path().to_owned())
}

/// The files the user picks in `dialog`, or `None` where they cancel it.
pub fn pick_files(
    ctx: &Context,
    dialog: AsyncFileDialog,
) -> io::Result<Pending<Option<Vec<PathBuf>>>> {
    answered(ctx, dialog.pick_files(), |files| {
        files.iter().map(|f| f.path().to_owned()).collect()
    })
}

/// The folder the user picks in `dialog`, or `None` where they cancel it.
pub fn pick_folder(ctx: &Context, dialog: AsyncFileDialog) -> io::Result<Pending<Option<PathBuf>>> {
    answered(ctx, dialog.pick_folder(), |folder| folder.path().to_owned())
}

/// The dialog's answer `picked` gives, waited for on a worker and made into what the caller
/// takes by `taken`; `None` where the user cancels.
fn answered<A: Send + 'static, T: Send + 'static>(
    ctx: &Context,
    picked: impl Future<Output = Option<A>> + Send + 'static,
    taken: fn(A) -> T,
) -> io::Result<Pending<Option<T>>> {
    Pending::spawn(ctx, "file dialog", move || {
        pollster::block_on(picked).map(taken)
    })
}
