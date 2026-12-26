//! Shared pieces of Northern Lights (the live globe).
//!
//! `geo` is the map math, `model` is the JSON the server sends to the globe,
//! and `alerts` decides which pins are allowed to pop up as a notification.
//! The `feeds` feature adds the headline readers the server uses.

pub mod alerts;
pub mod assist;
pub mod avwx;
pub mod baseline;
pub mod breaker;
pub mod cables;
pub mod command;
pub mod facts;
pub mod flightroute;
pub mod geo;
pub mod gnss;
pub mod hazmap;
pub mod infra;
pub mod model;
pub mod passes;
pub mod photos;
pub mod regions;
pub mod replay;
pub mod route;

#[cfg(feature = "feeds")]
pub mod countries;
#[cfg(feature = "feeds")]
pub mod mood;
#[cfg(feature = "feeds")]
pub mod places;
#[cfg(feature = "feeds")]
pub mod rss;
pub mod satshot;
#[cfg(feature = "feeds")]
pub mod text;
