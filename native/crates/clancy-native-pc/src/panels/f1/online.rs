//! Where the rows of a tab for playing together would stand: this engine has none, so there is no row, and the menu shows no such tab.
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Root,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Row {}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Done {
    Note(String),
    Type(Field),
    Quiet,
}

pub fn page() -> Page {
    Page::Root
}

pub fn set_page(_: Page) {}

pub fn parent(_: Page) -> Option<Page> {
    None
}

pub fn clipboard() -> Option<String> {
    None
}

pub fn label(_: &Path, row: Row) -> String {
    match row {}
}

pub fn switch(_: &Path, row: Row) -> Option<bool> {
    match row {}
}

pub fn value(_: &Path, row: Row) -> String {
    match row {}
}

pub fn about(row: Row) -> (String, Vec<String>) {
    match row {}
}

pub fn field(_: &Path, field: Field) -> (String, usize, bool) {
    match field {}
}

pub fn field_title(field: Field) -> &'static str {
    match field {}
}

pub fn commit(_: &Path, field: Field, _: &str) -> String {
    match field {}
}

pub fn run(_: &Path, row: Row, _: i32) -> Done {
    match row {}
}
