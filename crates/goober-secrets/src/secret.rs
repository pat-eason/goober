//! The type that holds a secret in memory.

use std::fmt;

use zeroize::Zeroizing;

/// A secret text, such as an API key.
///
/// Prints as `[redacted]`. Its memory is overwritten when it is dropped. It
/// cannot be cloned:
///
/// ```compile_fail,E0599
/// let key = goober_secrets::Secret::new("k".to_owned());
/// let copy = key.clone();
/// ```
///
/// Nor compared, because the time a comparison takes says something about the
/// value:
///
/// ```compile_fail,E0369
/// let key = goober_secrets::Secret::new("k".to_owned());
/// let same = key == goober_secrets::Secret::new("k".to_owned());
/// ```
///
/// It implements no serialization, so it cannot end up in a response, an event
/// or a file by being a field of something that does.
pub struct Secret(Zeroizing<String>);

impl Secret {
    /// Takes the text over without copying it.
    pub fn new(text: String) -> Self {
        Self(Zeroizing::new(text))
    }

    /// None when the bytes are not UTF-8. They are overwritten either way.
    pub(crate) fn from_bytes(bytes: Vec<u8>) -> Option<Self> {
        match String::from_utf8(bytes) {
            Ok(text) => Some(Self::new(text)),
            Err(err) => {
                drop(Zeroizing::new(err.into_bytes()));
                None
            }
        }
    }

    /// The secret itself. Use it where it is needed and keep no copy.
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// For the store that keeps secrets in memory, which has to own one.
    pub(crate) fn duplicate(&self) -> Self {
        Self::new(self.0.as_str().to_owned())
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[redacted]")
    }
}

#[cfg(test)]
mod tests {
    use zeroize::ZeroizeOnDrop;

    use super::*;

    #[test]
    fn redaction() {
        #[derive(Debug)]
        #[allow(dead_code)]
        struct Request {
            provider: &'static str,
            key: Option<Secret>,
        }
        let secret = Secret::new("sk-not-a-real-key".to_owned());
        assert_eq!(format!("{secret:?}"), "[redacted]");
        assert_eq!(format!("{secret:#?}"), "[redacted]");
        assert_eq!(secret.to_string(), "[redacted]");
        assert_eq!(format!("{secret:>40}"), "[redacted]");
        let request = Request {
            provider: "example",
            key: Some(secret),
        };
        let printed = format!("{request:?} {request:#?}");
        assert!(!printed.contains("sk-"), "{printed}");
        assert_eq!(printed.matches("[redacted]").count(), 2);
    }

    #[test]
    fn a_secret_is_overwritten_when_dropped() {
        // Freed memory cannot be read in safe code. So this only checks that
        // the field is a type that overwrites itself when it is dropped.
        fn overwrites_on_drop<T: ZeroizeOnDrop>(_: &T) {}
        overwrites_on_drop(&Secret::new("sk-not-a-real-key".to_owned()).0);
    }

    #[test]
    fn taking_a_secret_over_makes_no_copy() {
        let text = "sk-not-a-real-key".to_owned();
        let place = text.as_ptr();
        let secret = Secret::new(text);
        assert_eq!(secret.expose().as_ptr(), place);
        let bytes = b"sk-not-a-real-key".to_vec();
        let place = bytes.as_ptr();
        let secret = Secret::from_bytes(bytes).expect("UTF-8");
        assert_eq!(secret.expose().as_ptr(), place);
        assert!(Secret::from_bytes(vec![0xFF, 0xFE]).is_none());
    }
}
