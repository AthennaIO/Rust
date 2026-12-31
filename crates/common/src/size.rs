const KILOBYTE: u64 = 1024;
const MEGABYTE: u64 = 1024 * KILOBYTE;
const GIGABYTE: u64 = 1024 * MEGABYTE;

/// Write a size as a person says it: `16.megabytes()`, in bytes.
///
/// A kilobyte has 1024 bytes, as in [`Parser::byte_to_size`](crate::Parser::byte_to_size).
/// It works with any number and returns a `usize`, so two of them can be added:
/// `1.megabytes() + 512.kilobytes()`. A negative number is no size at all, and a size too
/// big for a `usize` is the biggest one.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// assert_eq!(2.kilobytes(), 2048);
/// assert_eq!(1.5.megabytes(), 1536.kilobytes());
/// ```
pub trait Size: private::Amount {
    /// Read the number as bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(512.bytes(), 512);
    /// ```
    fn bytes(self) -> usize {
        self.times(1)
    }

    /// Read the number as kilobytes of 1024 bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(2.kilobytes(), 2048);
    /// ```
    fn kilobytes(self) -> usize {
        self.times(KILOBYTE)
    }

    /// Read the number as megabytes of 1024 kilobytes.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(16.megabytes(), 16 * 1024 * 1024);
    /// ```
    fn megabytes(self) -> usize {
        self.times(MEGABYTE)
    }

    /// Read the number as gigabytes of 1024 megabytes.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(1.gigabytes(), 1024.megabytes());
    /// ```
    fn gigabytes(self) -> usize {
        self.times(GIGABYTE)
    }
}

/// Outside of the crate, only the units appear in the list of methods of a number.
mod private {
    pub trait Amount: Sized {
        /// Convert to bytes, in a unit that has this many bytes.
        #[doc(hidden)]
        fn times(self, bytes: u64) -> usize;
    }
}

macro_rules! integers {
    ($($integer:ty),*) => {
        $(
            impl Size for $integer {}

            impl private::Amount for $integer {
                fn times(self, bytes: u64) -> usize {
                    // A negative number is no size, and the biggest size is better than an
                    // overflow.
                    let number = u64::try_from(self).unwrap_or(0);

                    usize::try_from(number.saturating_mul(bytes)).unwrap_or(usize::MAX)
                }
            }
        )*
    };
}

integers!(u8, u16, u32, u64, usize, i32, i64);

impl Size for f64 {}

impl private::Amount for f64 {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss,
        reason = "a size is rounded down to whole bytes, and a cast of a float saturates"
    )]
    fn times(self, bytes: u64) -> usize {
        let size = self * bytes as f64;

        if size.is_nan() || size <= 0.0 {
            return 0;
        }

        size as usize
    }
}

#[cfg(test)]
mod tests {
    use super::Size;

    #[test]
    fn each_unit_has_1024_of_the_one_before() {
        assert_eq!(1.kilobytes(), 1024);
        assert_eq!(1.megabytes(), 1024 * 1024);
        assert_eq!(1.gigabytes(), 1024 * 1024 * 1024);
        assert_eq!(0.5.kilobytes(), 512);
    }

    #[test]
    fn a_negative_size_is_none_and_a_huge_one_is_the_biggest() {
        assert_eq!((-1).megabytes(), 0);
        assert_eq!((-1.0).megabytes(), 0);
        assert_eq!(f64::NAN.megabytes(), 0);
        assert_eq!(u64::MAX.gigabytes(), usize::MAX);
        assert_eq!(f64::INFINITY.gigabytes(), usize::MAX);
    }
}
