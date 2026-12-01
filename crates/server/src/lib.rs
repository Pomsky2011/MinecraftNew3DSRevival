//! The integrated server (DESIGN.md §4.2): `lcer-core` driven at 20 ticks a second, exchanging
//! `lcer-protocol` messages with the client. Nothing here knows the 3DS.

// Not used yet, but already linked so the release feature reaches them (DESIGN.md §5.6).
use lcer_core as _;
use lcer_protocol as _;
