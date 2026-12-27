library/core/src/option.rs

//! Optional values.

//! Type Option represents an optional value: every Option is either Some and contains a value, or None, and does not.

pub enum Option\<T> { None, Some(T) }
