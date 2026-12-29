#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

pub mod error;
pub mod identity;
pub mod pairing;
pub mod policy;
pub mod protocol;
mod registry;
