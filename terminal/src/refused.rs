//! Why something was not done, said to whoever asked for it.

/// What is wrong, and what to do about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    pub detail: String,
    pub fix: String,
}

impl Refused {
    pub fn new(detail: impl Into<String>, fix: impl Into<String>) -> Refused {
        Refused {
            detail: detail.into(),
            fix: fix.into(),
        }
    }

    /// A fault of the terminal itself.
    pub fn of_the_terminal(detail: impl Into<String>) -> Refused {
        Refused::new(detail, "try it in another terminal")
    }
}
