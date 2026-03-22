use core::str;
use std::fmt::{Debug, Display};
use std::mem::{ManuallyDrop, transmute};
use std::sync::Arc;

static EMPTY_STR: &str = "";

struct SillyString(ManuallyDrop<String>);

impl SillyString {
    /// SAFETY: returned value can never be dropped, or made mutable
    unsafe fn string_from_static(s: &'static str) -> Self {
        Self(unsafe {
            ManuallyDrop::new(String::from_raw_parts(
                s.as_ptr() as *mut u8,
                s.len(),
                s.len(),
            ))
        })
    }

    fn as_str(&self) -> &'static str {
        // this is safe because we built this "string" from a static str
        unsafe { transmute::<&str, &'static str>(self.0.as_str()) }
    }

    fn as_ref(&self) -> &String {
        &self.0
    }
}

struct CountedSillyString(ManuallyDrop<String>);

impl CountedSillyString {
    /// SAFETY: returned value can never be dropped, or made mutable
    unsafe fn string_from_arc(a: Arc<str>) -> Self {
        let len = a.len();
        let raw = Arc::into_raw(a);
        let s = String::from_raw_parts(raw as *mut u8, len, len);

        Self(ManuallyDrop::new(s))
    }

    fn as_str(&self) -> &'static str {
        // this is safe because we built this "string" from a static str
        unsafe { transmute::<&str, &'static str>(self.0.as_str()) }
    }

    fn as_ref(&self) -> &String {
        &self.0
    }

    fn clone_arc(&self) -> Arc<str> {
        unsafe {
            let str_ptr: *const str =
                std::ptr::slice_from_raw_parts(self.0.as_ptr(), self.0.len()) as *const str;

            Arc::increment_strong_count(str_ptr);
            let arc: Arc<str> = Arc::from_raw(str_ptr);
            arc
        }
    }
}

impl Clone for CountedSillyString {
    fn clone(&self) -> Self {
        unsafe {
            // we upgrade it to an Arc to ensure correct reference count
            let str_ptr: *const str =
                std::ptr::slice_from_raw_parts(self.0.as_ptr(), self.0.len()) as *const str;

            Arc::increment_strong_count(str_ptr);
            let arc: Arc<str> = Arc::from_raw(str_ptr);
            CountedSillyString::string_from_arc(arc)
        }
    }
}

impl Drop for CountedSillyString {
    fn drop(&mut self) {
        // we reconstruct the Arc to ensure the reference count is decremented correctly
        unsafe {
            let str_ptr: *const str =
                std::ptr::slice_from_raw_parts(self.0.as_ptr(), self.0.len()) as *const str;
            let _arc: Arc<str> = Arc::from_raw(str_ptr);
        }
    }
}

#[allow(private_interfaces)] // users shouldnt be able to use the inner types
pub enum BetterString {
    Owned(String),
    Static(SillyString),
    Counted(CountedSillyString),
}

impl BetterString {
    pub fn new() -> Self {
        BetterString::Static(unsafe { SillyString::string_from_static(EMPTY_STR) })
    }

    pub fn new_static(s: &'static str) -> Self {
        BetterString::Static(unsafe { SillyString::string_from_static(s) })
    }

    pub fn new_owned(s: String) -> Self {
        BetterString::Owned(s)
    }

    pub fn new_counted(s: Arc<str>) -> Self {
        BetterString::Counted(unsafe { CountedSillyString::string_from_arc(s) })
    }

    pub fn get_counted(&self) -> Arc<str> {
        match self {
            BetterString::Owned(s) => Arc::from(s.as_str()),
            BetterString::Static(s) => Arc::from(s.as_str()),
            BetterString::Counted(s) => s.clone_arc(),
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            BetterString::Owned(s) => s.as_str(),
            BetterString::Static(s) => s.as_str(),
            BetterString::Counted(s) => s.as_str(),
        }
    }

    pub fn is_empty(&self) -> bool {
        match self {
            BetterString::Owned(s) => s.is_empty(),
            BetterString::Static(s) => s.0.is_empty(),
            BetterString::Counted(s) => s.0.is_empty(),
        }
    }

    #[inline]
    pub fn as_fake_string(&self) -> &String {
        match self {
            BetterString::Owned(s) => s,
            BetterString::Static(s) => s.as_ref(),
            BetterString::Counted(s) => s.as_ref(),
        }
    }

    pub fn mut_string(&mut self) -> &mut String {
        match self {
            BetterString::Owned(s) => s,
            BetterString::Static(_) => {
                *self = BetterString::Owned(String::new());
                match self {
                    BetterString::Owned(s) => s,
                    BetterString::Static(_) => unreachable!(), // we just changed it to Owned
                    BetterString::Counted(_) => unreachable!(), // we just changed it to Owned
                }
            }
            BetterString::Counted(_) => {
                *self = BetterString::Owned(String::new());
                match self {
                    BetterString::Owned(s) => s,
                    BetterString::Static(_) => unreachable!(), // we just changed it to Owned
                    BetterString::Counted(_) => unreachable!(), // we just changed it to Owned
                }
            }
        }
    }

    pub fn len(&self) -> usize {
        match self {
            BetterString::Owned(s) => s.len(),
            BetterString::Static(s) => s.0.len(),
            BetterString::Counted(s) => s.0.len(),
        }
    }

    pub fn clear(&mut self) {
        *self = Self::new();
    }
}

impl Clone for BetterString {
    fn clone(&self) -> Self {
        match self {
            BetterString::Owned(s) => BetterString::Owned(s.clone()),
            BetterString::Static(s) => BetterString::new_static(s.as_str()),
            BetterString::Counted(s) => {
                // we clone the CountedSillyString, which increments the reference count
                BetterString::Counted(s.clone())
            }
        }
    }
}

impl PartialEq for BetterString {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}
impl Eq for BetterString {}

impl PartialOrd for BetterString {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for BetterString {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.as_str().cmp(other.as_str())
    }
}
impl Default for BetterString {
    fn default() -> Self {
        BetterString::new()
    }
}

impl Debug for BetterString {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&self.as_str(), f)
    }
}

impl std::hash::Hash for BetterString {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}

impl From<String> for BetterString {
    fn from(s: String) -> Self {
        BetterString::Owned(s)
    }
}

impl From<&'static str> for BetterString {
    fn from(s: &'static str) -> Self {
        BetterString::new_static(s)
    }
}

impl From<Arc<str>> for BetterString {
    fn from(s: Arc<str>) -> Self {
        BetterString::new_counted(s)
    }
}

impl From<&Arc<str>> for BetterString {
    fn from(s: &Arc<str>) -> Self {
        BetterString::new_counted(s.clone())
    }
}

impl Display for BetterString {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.as_str(), f)
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_better_string() {
        let mut bs = BetterString::new();
        assert!(bs.is_empty());
        bs.mut_string().push_str("Hello, World!");
        assert_eq!(bs.as_str(), "Hello, World!");
        assert!(!bs.is_empty());
        assert_eq!(bs.len(), 13);

        let bs2 = bs.clone();
        assert_eq!(bs, bs2);
        assert_eq!(bs2.len(), 13);
    }

    #[test]
    fn test_counted_better_string() {
        let arc_str: Arc<str> = Arc::from("Hello, Counted World!");
        let mut bs = BetterString::new_counted(arc_str.clone());
        assert_eq!(bs.as_str(), "Hello, Counted World!");
        assert!(!bs.is_empty());
        assert_eq!(bs.len(), 21);
        assert_eq!(Arc::strong_count(&arc_str), 2);

        let bs2 = bs.clone();
        assert_eq!(bs, bs2);
        assert_eq!(bs2.len(), 21);
        assert_eq!(Arc::strong_count(&arc_str), 3);

        let a = bs2.get_counted();
        assert_eq!(&*a, "Hello, Counted World!");
        assert_eq!(Arc::strong_count(&a), 4);

        drop(bs);
        assert_eq!(Arc::strong_count(&arc_str), 3);
        drop(bs2);
        assert_eq!(Arc::strong_count(&arc_str), 2);
        drop(a);
        assert_eq!(Arc::strong_count(&arc_str), 1);
        // The original Arc should still be valid
        assert_eq!(&*arc_str, "Hello, Counted World!");
        assert_eq!(Arc::strong_count(&arc_str), 1);
    }

    #[test]
    fn test_mutation() {
        let arc_str: Arc<str> = Arc::from("Hello, Counted World!");
        let mut bs = BetterString::new_counted(arc_str.clone());
        assert_eq!(bs.as_str(), "Hello, Counted World!");
        assert!(!bs.is_empty());
        assert_eq!(bs.len(), 21);
        assert_eq!(Arc::strong_count(&arc_str), 2);

        let r = &mut bs;
        *r = BetterString::new_owned(String::from("New String!"));
        assert_eq!(r.as_str(), "New String!");
        assert_eq!(Arc::strong_count(&arc_str), 1);
    }
}
