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
    let picked = dialog.pick_file();
    Pending::spawn(ctx, "file dialog", move || {
        pollster::block_on(picked).map(|file| file.path().to_owned())
    })
}

/// Where the user saves in `dialog`, or `None` where they cancel it.
pub fn save_file(ctx: &Context, dialog: AsyncFileDialog) -> io::Result<Pending<Option<PathBuf>>> {
    let picked = dialog.save_file();
    Pending::spawn(ctx, "file dialog", move || {
        pollster::block_on(picked).map(|file| file.path().to_owned())
    })
}

/// The files the user picks in `dialog`, or `None` where they cancel it.
pub fn pick_files(
    ctx: &Context,
    dialog: AsyncFileDialog,
) -> io::Result<Pending<Option<Vec<PathBuf>>>> {
    let picked = dialog.pick_files();
    Pending::spawn(ctx, "file dialog", move || {
        pollster::block_on(picked).map(|files| files.iter().map(|f| f.path().to_owned()).collect())
    })
}

/// The folder the user picks in `dialog`, or `None` where they cancel it.
pub fn pick_folder(ctx: &Context, dialog: AsyncFileDialog) -> io::Result<Pending<Option<PathBuf>>> {
    let picked = dialog.pick_folder();
    Pending::spawn(ctx, "file dialog", move || {
        pollster::block_on(picked).map(|folder| folder.path().to_owned())
    })
}
