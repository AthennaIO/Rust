//! Every random value of the framework comes from here, and here it comes from the
//! operating system. Never use another source: tokens and passwords depend on it.

pub(crate) const DIGITS_AND_LETTERS: &[u8] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
pub(crate) const DIGITS_AND_CAPITALS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

/// Fill the list with random bytes.
#[allow(clippy::panic)]
pub(crate) fn fill(bytes: &mut [u8]) {
    if let Err(error) = getrandom::fill(bytes) {
        // Continuing would create tokens that anyone can guess.
        panic!("The operating system could not create random values: {error}");
    }
}

/// Create a text with characters of the alphabet, each one with the same chance.
pub(crate) fn text(alphabet: &[u8], size: usize) -> String {
    // A byte has 256 values. The ones after the last complete turn of the alphabet are
    // refused, or its first characters would appear more often.
    let limit = 256 - 256 % alphabet.len();
    let mut result = String::with_capacity(size);
    let mut bytes = [0; 64];

    while result.len() < size {
        fill(&mut bytes);

        let characters = bytes
            .iter()
            .map(|byte| usize::from(*byte))
            .filter(|byte| *byte < limit)
            .map(|byte| char::from(alphabet[byte % alphabet.len()]));

        result.extend(characters.take(size - result.len()));
    }

    result
}

/// Choose a position of a list with `size` items, which cannot be empty.
pub(crate) fn index(size: usize) -> usize {
    below(size as u64) as usize
}

/// Choose a number from 0 to `limit - 1`. When the limit is 0, any number is valid.
pub(crate) fn below(limit: u64) -> u64 {
    loop {
        let mut bytes = [0; 8];

        fill(&mut bytes);

        let number = u64::from_ne_bytes(bytes);

        if limit == 0 {
            return number;
        }

        // Same reason as in `text`: refuse what is after the last complete turn.
        if number < u64::MAX - u64::MAX % limit {
            return number % limit;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_character_has_the_same_chance() {
        for alphabet in [DIGITS_AND_LETTERS, DIGITS_AND_CAPITALS] {
            let size = 200_000;
            let mut counts = [0_usize; 256];

            text(alphabet, size)
                .bytes()
                .for_each(|byte| counts[usize::from(byte)] += 1);

            let expected = size / alphabet.len();

            for character in alphabet {
                let count = counts[usize::from(*character)];

                // More than 10 standard deviations, so it never fails by chance.
                assert!(
                    count.abs_diff(expected) < expected / 4,
                    "{character}: {count}"
                );
            }
        }
    }

    #[test]
    fn below_reaches_every_number_and_never_the_limit() {
        let mut seen = [false; 5];

        (0..1_000).for_each(|_| seen[below(5) as usize] = true);

        assert_eq!(seen, [true; 5]);
        assert_eq!(below(1), 0);
    }
}
