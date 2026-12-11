//! A recording read over HTTP with Range requests.

/// What a `Content-Range` header says: the bytes a 206 answer holds, or a 416's size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentRange {
    /// `bytes first-last/total`.
    Part { first: u64, last: u64, total: u64 },
    /// `bytes */total`.
    Unsatisfied { total: u64 },
}

/// The largest size a reader takes from a server: 2^53, as far as a JavaScript number counts
/// exactly, which the Open page reads sizes into.
pub const MOST: u64 = 1 << 53;

/// `header` read strictly: the unit `bytes`, then whole numbers of digits alone with
/// `first <= last < total` and `total <= MOST`, and nothing after.
pub fn content_range(header: &str) -> Option<ContentRange> {
    let number = |digits: &str| {
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        digits.parse::<u64>().ok().filter(|&n| n <= MOST)
    };
    let (range, total) = header.strip_prefix("bytes ")?.split_once('/')?;
    let total = number(total)?;
    if range == "*" {
        return Some(ContentRange::Unsatisfied { total });
    }
    let (first, last) = range.split_once('-')?;
    let (first, last) = (number(first)?, number(last)?);
    (first <= last && last < total).then_some(ContentRange::Part { first, last, total })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_content_range_is_read_strictly() {
        let part = |first, last, total| Some(ContentRange::Part { first, last, total });
        assert_eq!(content_range("bytes 0-99/100"), part(0, 99, 100));
        assert_eq!(content_range("bytes 5-5/6"), part(5, 5, 6));
        assert_eq!(
            content_range("bytes 007-9/10"),
            part(7, 9, 10),
            "leading zeros"
        );
        assert_eq!(
            content_range("bytes 0-9007199254740991/9007199254740992"),
            part(0, (1 << 53) - 1, 1 << 53)
        );
        assert_eq!(
            content_range("bytes */4700"),
            Some(ContentRange::Unsatisfied { total: 4700 })
        );
        assert_eq!(
            content_range("bytes */0"),
            Some(ContentRange::Unsatisfied { total: 0 })
        );
        for hostile in [
            "",
            "bytes",
            "bytes ",
            "bytes 0-99",
            "bytes 0-99/",
            "bytes -99/100",
            "bytes 0-/100",
            "bytes 0-99/*",
            "bytes */",
            "bytes */-1",
            "bytes */+1",
            "bytes +0-99/100",
            "bytes 0-+99/100",
            "bytes 0-99/+100",
            "bytes -0-99/100",
            "bytes 0 -99/100",
            "bytes 0- 99/100",
            "bytes 0-99 /100",
            "bytes 0-99/ 100",
            " bytes 0-99/100",
            "bytes  0-99/100",
            "bytes 0-99/100 ",
            "bytes 0-99/100\0",
            "bytes 0-99/100x",
            "bytes 0-99/100/100",
            "bytes 0-99-100/200",
            "Bytes 0-99/100",
            "items 0-99/100",
            "bytes=0-99/100",
            "bytes 0x0-99/100",
            "bytes 1e2-99/100",
            "bytes ٠-٩/١٠",
            "bytes 99-0/100",
            "bytes 0-100/100",
            "bytes 100-100/100",
            "bytes 0-0/0",
            "bytes 0-9/9007199254740993",
            "bytes */9007199254740993",
            "bytes 0-1/123456789012345678901",
            "bytes 123456789012345678901-1/2",
            "bytes 0-18446744073709551616/18446744073709551617",
            "bytes 0-99/100,0-99/100",
        ] {
            assert_eq!(content_range(hostile), None, "{hostile:?}");
        }
    }
}
