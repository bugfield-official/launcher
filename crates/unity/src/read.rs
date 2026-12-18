//! A cursor over bytes with both byte orders, as Unity formats switch between them.

use crate::error::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Order {
    Big,
    Little,
}

pub(crate) struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
    pub(crate) order: Order,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(bytes: &'a [u8], order: Order) -> Self {
        Reader {
            bytes,
            pos: 0,
            order,
        }
    }

    pub(crate) fn pos(&self) -> usize {
        self.pos
    }

    pub(crate) fn take(&mut self, n: usize, what: &'static str) -> Result<&'a [u8]> {
        let have = self.bytes.len() - self.pos;
        if n > have {
            return Err(Error::Truncated {
                what,
                at: self.pos,
                need: n,
                have,
            });
        }
        let out = &self.bytes[self.pos..self.pos + n];
        self.pos += n;
        Ok(out)
    }

    fn array<const N: usize>(&mut self, what: &'static str) -> Result<[u8; N]> {
        let mut out: [u8; N] = self
            .take(N, what)?
            .try_into()
            .expect("take returns N bytes");
        if self.order == Order::Little {
            out.reverse();
        }
        Ok(out)
    }

    pub(crate) fn u8(&mut self, what: &'static str) -> Result<u8> {
        Ok(self.take(1, what)?[0])
    }

    pub(crate) fn u16(&mut self, what: &'static str) -> Result<u16> {
        self.array(what).map(u16::from_be_bytes)
    }

    pub(crate) fn i16(&mut self, what: &'static str) -> Result<i16> {
        self.array(what).map(i16::from_be_bytes)
    }

    pub(crate) fn u32(&mut self, what: &'static str) -> Result<u32> {
        self.array(what).map(u32::from_be_bytes)
    }

    pub(crate) fn i32(&mut self, what: &'static str) -> Result<i32> {
        self.array(what).map(i32::from_be_bytes)
    }

    pub(crate) fn i64(&mut self, what: &'static str) -> Result<i64> {
        self.array(what).map(i64::from_be_bytes)
    }

    /// A string ended by a zero byte (the zero is consumed, not returned).
    pub(crate) fn cstr(&mut self, what: &'static str) -> Result<String> {
        let rest = &self.bytes[self.pos..];
        let len = rest.iter().position(|&b| b == 0).ok_or(Error::Truncated {
            what,
            at: self.pos,
            need: rest.len() + 1,
            have: rest.len(),
        })?;
        let text = String::from_utf8_lossy(&rest[..len]).into_owned();
        self.pos += len + 1;
        Ok(text)
    }

    /// Moves to the next multiple of `n` counted from the start of the bytes.
    pub(crate) fn align(&mut self, n: usize, what: &'static str) -> Result<()> {
        let pad = self.pos.next_multiple_of(n) - self.pos;
        self.take(pad, what).map(|_| ())
    }
}
