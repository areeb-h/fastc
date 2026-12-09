//! Canonical cache manifests. A short lookup hash is never proof of identity.
//! Not connected to production cache until toolchain dependencies are tracked.

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Manifest {
    bytes: Vec<u8>,
}

impl Manifest {
    pub(crate) fn new(namespace: &[u8]) -> Self {
        let mut manifest = Self { bytes: b"FASTC-ARTIFACT\0\x01".to_vec() };
        manifest.field(b"namespace", namespace);
        manifest
    }

    pub(crate) fn field(&mut self, name: &[u8], value: &[u8]) {
        for part in [name, value] {
            self.bytes.extend_from_slice(&(part.len() as u64).to_le_bytes());
            self.bytes.extend_from_slice(part);
        }
    }

    pub(crate) fn matches(&self, stored: &[u8]) -> bool {
        self.bytes == stored
    }

    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::Manifest;

    #[test]
    fn boundaries_are_unambiguous() {
        let mut a = Manifest::new(b"binary");
        let mut b = Manifest::new(b"binary");
        a.field(b"ab", b"c");
        b.field(b"a", b"bc");
        assert_ne!(a, b);
    }

    #[test]
    fn namespace_and_order_matter() {
        let mut a = Manifest::new(b"binary");
        let mut b = Manifest::new(b"object");
        a.field(b"flag", b"-O3");
        b.field(b"flag", b"-O3");
        assert_ne!(a, b);
        let mut c = Manifest::new(b"binary");
        c.field(b"flag", b"-g");
        c.field(b"flag", b"-O3");
        a.field(b"flag", b"-g");
        assert_ne!(a, c);
    }

    #[test]
    fn exact_match_rejects_truncated_or_changed_manifest() {
        let mut a = Manifest::new(b"binary");
        a.field(b"source", b"hello");
        assert!(a.matches(a.as_bytes()));
        assert!(!a.matches(&a.as_bytes()[..a.as_bytes().len() - 1]));
        let mut changed = a.as_bytes().to_vec();
        let last = changed.len() - 1;
        changed[last] ^= 1;
        assert!(!a.matches(&changed));
    }
}
