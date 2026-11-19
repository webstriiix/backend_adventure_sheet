#![allow(
    clippy::collapsible_if,
    clippy::unnecessary_lazy_evaluations,
    clippy::map_clone,
    clippy::needless_question_mark,
    clippy::redundant_closure
)]

pub mod config;
pub mod db;
pub mod docs;
pub mod error;
pub mod handlers;
pub mod importers;
pub mod models;
pub mod routes;
pub mod services;
