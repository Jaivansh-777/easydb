//! EasyDB engine: page storage, write-ahead log, B+ trees, transactions and EasyQuery.
//!
//! This crate has no network code. It does not use another database underneath.

mod btree;
mod catalog;
mod check;
mod db;
mod encode;
mod error;
mod exec;
mod pager;
pub mod query;
pub mod value;

pub use catalog::{
    CollectionDef, CollectionInfo, DefaultValue, FieldDef, FieldType,
    check_name as check_collection_name,
};
pub use check::CheckReport;
pub use db::{Database, Options, Stats, Transaction};
pub use error::{Error, ErrorCode, Result};
pub use exec::{Outcome, Rows};
pub use pager::private_file;
#[doc(hidden)]
pub use pager::{DiskHook, DiskOp};
pub use query::ast::{CompareOp, Expr, GetQuery, SortKey, Statement};
pub use value::Value;
