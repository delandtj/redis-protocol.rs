//! Invariant: a frame's advertised `encode_len` must equal the number of bytes actually
//! written when encoding it, and must leave no slack in the destination buffer.
//!
//! `extend_encode` sizes the buffer with `zero_extend(buf, frame.encode_len(..))` and then
//! writes the frame. If `encode_len` over-reports, the excess zero bytes stay in the buffer
//! and are handed to the transport by the `tokio_util::codec::Encoder` impls, which discard
//! the returned length. That desynchronizes the connection for every subsequent frame.
//!
//! This is the regression guard for the pre-6.0.1 `digits_in_usize` / `digits_in_i64`, which
//! over-counted by one for integers of 15 or more digits sitting just below a decade
//! boundary. See `docs/adr/0001-contemporary-rust-modernization.md`, Amendment 1 item A-2.

use bytes::BytesMut;

/// Integers whose decimal length the f64-based implementation got wrong, plus ordinary
/// values and the type's extremes.
fn integer_cases() -> Vec<i64> {
  let mut cases = vec![0, 1, -1, 9, 10, -10, 38473, -74834, i64::MAX, i64::MIN];

  for exp in 0 .. 19u32 {
    if let Some(base) = 10i64.checked_pow(exp) {
      for magnitude in [
        base.saturating_sub(2),
        base.saturating_sub(1),
        base,
        base.saturating_add(1),
      ] {
        cases.push(magnitude);
        cases.push(-magnitude);
      }
    }
  }

  cases
}

#[cfg(feature = "resp2")]
mod resp2 {
  use super::*;
  use redis_protocol::resp2::{
    encode::extend_encode,
    types::{BytesFrame, Resp2Frame as _},
  };

  fn assert_exact(frame: &BytesFrame, int_as_bulkstring: bool) {
    let advertised = frame.encode_len(int_as_bulkstring);
    let mut buf = BytesMut::new();
    let written = extend_encode(&mut buf, frame, int_as_bulkstring).unwrap();

    assert_eq!(
      advertised, written,
      "encode_len disagrees with bytes written for {:?} (int_as_bulkstring={})",
      frame, int_as_bulkstring
    );
    assert_eq!(
      written,
      buf.len(),
      "encoding {:?} (int_as_bulkstring={}) left {} slack byte(s) in the buffer: {:?}",
      frame,
      int_as_bulkstring,
      buf.len() - written,
      buf.as_ref()
    );
  }

  #[test]
  fn integer_encode_len_is_exact() {
    for value in integer_cases() {
      for int_as_bulkstring in [false, true] {
        assert_exact(&BytesFrame::Integer(value), int_as_bulkstring);
      }
    }
  }

  #[test]
  fn frame_encode_len_is_exact() {
    let frames = vec![
      BytesFrame::Null,
      BytesFrame::SimpleString("OK".into()),
      BytesFrame::Error("ERR unknown command".into()),
      BytesFrame::BulkString("foobarbaz".into()),
      BytesFrame::BulkString("".into()),
      BytesFrame::Array(vec![
        BytesFrame::BulkString("SET".into()),
        BytesFrame::Integer(999_999_999_999_999),
        BytesFrame::Null,
      ]),
      BytesFrame::Array(vec![]),
    ];

    for frame in &frames {
      for int_as_bulkstring in [false, true] {
        assert_exact(frame, int_as_bulkstring);
      }
    }
  }
}

#[cfg(feature = "resp3")]
mod resp3 {
  use super::*;
  use redis_protocol::resp3::{
    encode::complete::extend_encode,
    types::{BytesFrame, Resp3Frame as _},
  };

  fn assert_exact(frame: &BytesFrame, int_as_blobstring: bool) {
    let advertised = frame.encode_len(int_as_blobstring);
    let mut buf = BytesMut::new();
    let written = extend_encode(&mut buf, frame, int_as_blobstring).unwrap();

    assert_eq!(
      advertised, written,
      "encode_len disagrees with bytes written for {:?} (int_as_blobstring={})",
      frame, int_as_blobstring
    );
    assert_eq!(
      written,
      buf.len(),
      "encoding {:?} (int_as_blobstring={}) left {} slack byte(s) in the buffer: {:?}",
      frame,
      int_as_blobstring,
      buf.len() - written,
      buf.as_ref()
    );
  }

  #[test]
  fn number_encode_len_is_exact() {
    for value in integer_cases() {
      for int_as_blobstring in [false, true] {
        assert_exact(
          &BytesFrame::Number {
            data:       value,
            attributes: None,
          },
          int_as_blobstring,
        );
      }
    }
  }

  #[test]
  fn frame_encode_len_is_exact() {
    let frames = vec![
      BytesFrame::Null,
      BytesFrame::SimpleString {
        data:       "OK".into(),
        attributes: None,
      },
      BytesFrame::BlobString {
        data:       "foobarbaz".into(),
        attributes: None,
      },
      BytesFrame::Boolean {
        data:       true,
        attributes: None,
      },
      BytesFrame::Array {
        data:       vec![
          BytesFrame::BlobString {
            data:       "SET".into(),
            attributes: None,
          },
          BytesFrame::Number {
            data:       999_999_999_999_999,
            attributes: None,
          },
          BytesFrame::Null,
        ],
        attributes: None,
      },
    ];

    for frame in &frames {
      for int_as_blobstring in [false, true] {
        assert_exact(frame, int_as_blobstring);
      }
    }
  }
}
