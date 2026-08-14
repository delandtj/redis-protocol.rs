use crate::error::{RedisParseError, RedisProtocolError, RedisProtocolErrorKind};
use core::str;
use crc16::{State, XMODEM};

use crate::types::REDIS_CLUSTER_SLOTS;
#[cfg(feature = "bytes")]
use bytes::BytesMut;

/// Returns the number of bytes necessary to encode a string representation of `d`.
pub fn digits_in_usize(d: usize) -> usize {
  // `checked_ilog10` returns `None` only for 0, which still needs one byte.
  d.checked_ilog10().unwrap_or(0) as usize + 1
}

/// Returns the number of bytes necessary to encode a string representation of `d`.
pub fn digits_in_i64(d: i64) -> usize {
  let prefix = if d.is_negative() { 1 } else { 0 };

  prefix + d.unsigned_abs().checked_ilog10().unwrap_or(0) as usize + 1
}

pub fn isize_to_usize<T>(val: isize) -> Result<usize, RedisParseError<T>> {
  if val >= 0 {
    Ok(val as usize)
  } else {
    Err(RedisParseError::new_custom("isize_to_usize", "Invalid length."))
  }
}

/// Extend the buffer by `amt`.
#[cfg(feature = "bytes")]
#[cfg_attr(docsrs, doc(cfg(feature = "bytes")))]
pub fn zero_extend(buf: &mut BytesMut, amt: usize) {
  buf.resize(buf.len() + amt, 0);
}

/// Whether an error payload is a `MOVED` or `ASK` redirection.
pub(crate) fn is_redirection(payload: &str) -> bool {
  if payload.starts_with("MOVED") || payload.starts_with("ASK") {
    payload.split(' ').count() == 3
  } else {
    false
  }
}

/// Perform a crc16 XMODEM operation against a string slice.
fn crc16_xmodem(key: &[u8]) -> u16 {
  State::<XMODEM>::calculate(key) % REDIS_CLUSTER_SLOTS
}

/// Map a key to the corresponding cluster key slot.
///
/// ```ignore
/// $ redis-cli cluster keyslot "8xjx7vWrfPq54mKfFD3Y1CcjjofpnAcQ"
/// (integer) 5458
/// ```
///
/// ```
/// # use redis_protocol::redis_keyslot;
/// assert_eq!(redis_keyslot(b"8xjx7vWrfPq54mKfFD3Y1CcjjofpnAcQ"), 5458);
/// ```
pub fn redis_keyslot(key: &[u8]) -> u16 {
  let (mut i, mut j): (Option<usize>, Option<usize>) = (None, None);

  for (idx, c) in key.iter().enumerate() {
    if *c == b'{' {
      i = Some(idx);
      break;
    }
  }

  if i.is_none() || (i.is_some() && i.unwrap() == key.len() - 1) {
    return crc16_xmodem(key);
  }

  let i = i.unwrap();
  for (idx, c) in key[i + 1 ..].iter().enumerate() {
    if *c == b'}' {
      j = Some(idx);
      break;
    }
  }

  if j.is_none() {
    return crc16_xmodem(key);
  }

  let j = j.unwrap();
  if i + j == key.len() || j == 0 {
    crc16_xmodem(key)
  } else {
    crc16_xmodem(&key[i + 1 .. i + j + 1])
  }
}

/// Convert a string to a double, supporting "nan", "+inf" and "-inf".
pub fn str_to_f64(s: &str) -> Result<f64, RedisProtocolError> {
  // this is changing in newer versions of redis to lose the "+" prefix
  match s {
    "+inf" | "inf" => Ok(f64::INFINITY),
    "-inf" => Ok(f64::NEG_INFINITY),
    "nan" => Ok(f64::NAN),
    _ => s.parse::<f64>().map_err(|_| {
      RedisProtocolError::new(
        RedisProtocolErrorKind::Unknown,
        "Could not convert to floating point value.",
      )
    }),
  }
}

/// Convert bytes to a boolean.
pub(crate) fn bytes_to_bool(b: &[u8]) -> Option<bool> {
  match b {
    b"true" | b"TRUE" | b"t" | b"T" | b"1" => Some(true),
    b"false" | b"FALSE" | b"f" | b"F" | b"0" => Some(false),
    _ => None,
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use alloc::vec::Vec;

  // Ground truth for digit counting: the length of the value's own decimal rendering.
  // The pre-6.0.1 implementation derived this from `(d as f64).log10()`, which rounds `d`
  // to the nearest f64 before taking the logarithm and so over-counts by one for inputs
  // just below a decade boundary at 15 or more digits.
  #[test]
  fn digits_in_usize_matches_rendered_length() {
    for exp in 0 .. 20u32 {
      let base = match 10usize.checked_pow(exp) {
        Some(b) => b,
        None => break,
      };

      for d in [
        base.saturating_sub(2),
        base.saturating_sub(1),
        base,
        base.saturating_add(1),
      ] {
        assert_eq!(
          digits_in_usize(d),
          alloc::format!("{}", d).len(),
          "digits_in_usize({})",
          d
        );
      }
    }

    assert_eq!(digits_in_usize(0), 1);
    assert_eq!(digits_in_usize(usize::MAX), alloc::format!("{}", usize::MAX).len());
  }

  #[test]
  fn digits_in_i64_matches_rendered_length() {
    for exp in 0 .. 19u32 {
      let base = match 10i64.checked_pow(exp) {
        Some(b) => b,
        None => break,
      };

      for magnitude in [
        base.saturating_sub(2),
        base.saturating_sub(1),
        base,
        base.saturating_add(1),
      ] {
        for d in [magnitude, -magnitude] {
          assert_eq!(digits_in_i64(d), alloc::format!("{}", d).len(), "digits_in_i64({})", d);
        }
      }
    }

    assert_eq!(digits_in_i64(0), 1);
    assert_eq!(digits_in_i64(i64::MAX), alloc::format!("{}", i64::MAX).len());
    assert_eq!(digits_in_i64(i64::MIN), alloc::format!("{}", i64::MIN).len());
  }

  // The exact inputs that the f64 implementation got wrong. Kept as an explicit table so a
  // regression is legible without having to reason about float rounding.
  #[test]
  fn digits_in_number_regression_table() {
    let cases: [(u64, usize); 8] = [
      (999_999_999_999_998, 15),
      (999_999_999_999_999, 15),
      (9_999_999_999_999_998, 16),
      (9_999_999_999_999_999, 16),
      (99_999_999_999_999_998, 17),
      (99_999_999_999_999_999, 17),
      (999_999_999_999_999_998, 18),
      (999_999_999_999_999_999, 18),
    ];

    for (input, expected) in cases {
      assert_eq!(digits_in_usize(input as usize), expected, "digits_in_usize({})", input);
      assert_eq!(digits_in_i64(input as i64), expected, "digits_in_i64({})", input);
      assert_eq!(
        digits_in_i64(-(input as i64)),
        expected + 1,
        "digits_in_i64(-{})",
        input
      );
    }
  }

  fn read_kitten_file() -> Vec<u8> {
    include_bytes!("../tests/kitten.jpeg").to_vec()
  }

  #[test]
  fn should_crc16_123456789() {
    let key = "123456789";
    // 31C3
    let expected: u16 = 12739;
    let actual = redis_keyslot(key.as_bytes());

    assert_eq!(actual, expected);
  }

  #[test]
  fn should_crc16_with_brackets() {
    let key = "foo{123456789}bar";
    // 31C3
    let expected: u16 = 12739;
    let actual = redis_keyslot(key.as_bytes());

    assert_eq!(actual, expected);
  }

  #[test]
  fn should_crc16_with_brackets_no_padding() {
    let key = "{123456789}";
    // 31C3
    let expected: u16 = 12739;
    let actual = redis_keyslot(key.as_bytes());

    assert_eq!(actual, expected);
  }

  #[test]
  fn should_crc16_with_invalid_brackets_lhs() {
    let key = "foo{123456789";
    // 288A
    let expected: u16 = 10378;
    let actual = redis_keyslot(key.as_bytes());

    assert_eq!(actual, expected);
  }

  #[test]
  fn should_crc16_with_invalid_brackets_rhs() {
    let key = "foo}123456789";
    // 5B35 = 23349, 23349 % 16384 = 6965
    let expected: u16 = 6965;
    let actual = redis_keyslot(key.as_bytes());

    assert_eq!(actual, expected);
  }

  #[test]
  fn should_crc16_with_random_string() {
    let key = "8xjx7vWrfPq54mKfFD3Y1CcjjofpnAcQ";
    // 127.0.0.1:30001> cluster keyslot 8xjx7vWrfPq54mKfFD3Y1CcjjofpnAcQ
    // (integer) 5458
    let expected: u16 = 5458;
    let actual = redis_keyslot(key.as_bytes());

    assert_eq!(actual, expected);
  }

  #[test]
  fn should_hash_non_ascii_string_bytes() {
    let key = "💩 👻 💀 ☠️ 👽 👾";
    // 127.0.0.1:30001> cluster keyslot "💩 👻 💀 ☠️ 👽 👾"
    // (integer) 13954
    let expected: u16 = 13954;
    let actual = redis_keyslot(key.as_bytes());

    assert_eq!(actual, expected);
  }

  #[test]
  fn should_hash_non_ascii_string_bytes_with_tag() {
    let key = "💩 👻 💀{123456789}☠️ 👽 👾";
    // 127.0.0.1:30001> cluster keyslot "💩 👻 💀{123456789}☠️ 👽 👾"
    // (integer) 12739
    let expected: u16 = 12739;
    let actual = redis_keyslot(key.as_bytes());

    assert_eq!(actual, expected);
  }

  #[test]
  fn should_hash_non_utf8_string_bytes() {
    let key = read_kitten_file();
    let expected: u16 = 1589;
    let actual = redis_keyslot(&key);

    assert_eq!(actual, expected)
  }

  #[test]
  fn should_hash_non_utf8_string_bytes_with_tag() {
    let mut key = read_kitten_file();
    for (idx, c) in "{123456789}".as_bytes().iter().enumerate() {
      key[242 + idx] = *c;
    }

    let expected: u16 = 12739;
    let actual = redis_keyslot(&key);
    assert_eq!(actual, expected)
  }
}
