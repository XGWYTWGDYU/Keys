//! 只供 Verus 使用的入口，不参与产品编译。merge.rs 是产品里的同一个文件，不是副本。
#![feature(proc_macro_hygiene)]
#[path = "../crates/keys-core/src/merge.rs"]
mod merge;
mod model;
fn main() {}
