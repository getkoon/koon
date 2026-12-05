//! A doctor's finding — what is missing or wrong, and how to fix it — shared by the
//! Environment Doctor and the Capability Doctor.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub what: String,
    pub fix: String,
}
