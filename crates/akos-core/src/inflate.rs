//! Deflate with a 64 KB window: distance codes 30 and 31 are valid (lengths are standard).

const LEN_BASE: [u16; 29] = [3,4,5,6,7,8,9,10,11,13,15,17,19,23,27,31,35,43,51,59,67,83,99,115,131,163,195,227,258];
const LEN_EXTRA: [u8; 29] = [0,0,0,0,0,0,0,0,1,1,1,1,2,2,2,2,3,3,3,3,4,4,4,4,5,5,5,5,0];
const DIST_BASE: [u16; 32] = [1,2,3,4,5,7,9,13,17,25,33,49,65,97,129,193,257,385,513,769,1025,1537,2049,3073,4097,6145,8193,12289,16385,24577,32769,49153];
const DIST_EXTRA: [u8; 32] = [0,0,0,0,1,1,2,2,3,3,4,4,5,5,6,6,7,7,8,8,9,9,10,10,11,11,12,12,13,13,14,14];
const FAST: u32 = 11;

/// Huffman decoder: a lookup table for short codes, canonical walk for long ones.
struct Huff { fast: [u16; 1 << FAST], count: [u16; 16], symbol: [u16; 320] }

impl Huff {
    fn new(lens: &[u8]) -> Result<Huff, &'static str> {
        let mut h = Huff { fast: [0; 1 << FAST], count: [0; 16], symbol: [0; 320] };
        for &l in lens { h.count[l as usize] += 1; }
        h.count[0] = 0;
        let mut offs = [0u16; 16];
        let mut next = [0u32; 16];
        let (mut code, mut left) = (0u32, 1i32);
        for l in 1..16 {
            left = (left << 1) - h.count[l] as i32;
            if left < 0 { return Err("over-subscribed Huffman code"); }
            code = (code + h.count[l - 1] as u32) << 1;
            next[l] = code;
            if l < 15 { offs[l + 1] = offs[l] + h.count[l]; }
        }
        for (s, &l) in lens.iter().enumerate() {
            if l == 0 { continue; }
            let l = l as usize;
            h.symbol[offs[l] as usize] = s as u16;
            offs[l] += 1;
            let c = next[l];
            next[l] += 1;
            if l as u32 <= FAST {
                let mut j = (c.reverse_bits() >> (32 - l)) as usize;
                while j < (1 << FAST) { h.fast[j] = ((s as u16) << 4) | l as u16; j += 1 << l; }
            }
        }
        Ok(h)
    }
}

struct Bits<'a> { d: &'a [u8], pos: usize, buf: u64, n: u32 }

impl Bits<'_> {
    #[inline]
    fn refill(&mut self) {
        while self.n <= 56 && self.pos < self.d.len() {
            self.buf |= (self.d[self.pos] as u64) << self.n;
            self.pos += 1;
            self.n += 8;
        }
    }
    #[inline]
    fn drop_bits(&mut self, k: u32) -> Result<(), &'static str> {
        if k > self.n { return Err("unexpected end of stream"); }
        self.buf >>= k;
        self.n -= k;
        Ok(())
    }
    #[inline]
    fn get(&mut self, k: u32) -> Result<u32, &'static str> {
        if self.n < k { self.refill(); }
        let v = (self.buf & ((1u64 << k) - 1)) as u32;
        self.drop_bits(k)?;
        Ok(v)
    }
    #[inline]
    fn decode(&mut self, h: &Huff) -> Result<u16, &'static str> {
        if self.n < 15 { self.refill(); }
        let e = h.fast[(self.buf & ((1 << FAST) - 1)) as usize];
        if e != 0 {
            self.drop_bits((e & 15) as u32)?;
            return Ok(e >> 4);
        }
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for l in 1..16 {
            code |= ((self.buf >> (l - 1)) & 1) as i32;
            let count = h.count[l] as i32;
            if code - first < count {
                self.drop_bits(l as u32)?;
                return Ok(h.symbol[(index + code - first) as usize]);
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("invalid Huffman code")
    }
}

fn dynamic_tables(b: &mut Bits) -> Result<(Huff, Huff), &'static str> {
    const ORDER: [usize; 19] = [16,17,18,0,8,7,9,6,10,5,11,4,12,3,13,2,14,1,15];
    let nlit = b.get(5)? as usize + 257;
    let ndist = b.get(5)? as usize + 1;
    let ncode = b.get(4)? as usize + 4;
    let mut cl = [0u8; 19];
    for &i in &ORDER[..ncode] { cl[i] = b.get(3)? as u8; }
    let ch = Huff::new(&cl)?;
    let mut lens = [0u8; 320];
    let total = nlit + ndist;
    let mut i = 0;
    while i < total {
        let s = b.decode(&ch)?;
        let (val, rep) = match s {
            0..=15 => (s as u8, 1),
            16 => {
                if i == 0 { return Err("repeat with no previous length"); }
                (lens[i - 1], 3 + b.get(2)?)
            }
            17 => (0, 3 + b.get(3)?),
            _ => (0, 11 + b.get(7)?),
        };
        for _ in 0..rep {
            if i >= total { return Err("too many code lengths"); }
            lens[i] = val;
            i += 1;
        }
    }
    Ok((Huff::new(&lens[..nlit])?, Huff::new(&lens[nlit..total])?))
}

/// Decompresses raw deflate data into `out`, which must end up exactly `size` bytes long.
pub fn inflate(data: &[u8], size: usize, out: &mut Vec<u8>) -> Result<(), &'static str> {
    out.clear();
    out.reserve(size.min(1 << 28));
    let mut b = Bits { d: data, pos: 0, buf: 0, n: 0 };
    loop {
        let last = b.get(1)? == 1;
        match b.get(2)? {
            0 => {
                let pad = b.n & 7;
                b.drop_bits(pad)?;
                let len = b.get(16)?;
                if b.get(16)? != len ^ 0xFFFF { return Err("bad stored block"); }
                if out.len() + len as usize > size { return Err("output larger than index says"); }
                for _ in 0..len { out.push(b.get(8)? as u8); }
            }
            t @ (1 | 2) => {
                let (lit, dist) = if t == 1 {
                    let mut l = [8u8; 288];
                    l[144..256].fill(9);
                    l[256..280].fill(7);
                    (Huff::new(&l)?, Huff::new(&[5u8; 32])?)
                } else {
                    dynamic_tables(&mut b)?
                };
                loop {
                    let s = b.decode(&lit)? as usize;
                    if s < 256 {
                        if out.len() >= size { return Err("output larger than index says"); }
                        out.push(s as u8);
                    } else if s == 256 {
                        break;
                    } else {
                        let i = s - 257;
                        if i >= 29 { return Err("bad length code"); }
                        let len = LEN_BASE[i] as usize + b.get(LEN_EXTRA[i] as u32)? as usize;
                        let d = b.decode(&dist)? as usize;
                        if d >= 32 { return Err("bad distance code"); }
                        let back = DIST_BASE[d] as usize + b.get(DIST_EXTRA[d] as u32)? as usize;
                        if back > out.len() { return Err("distance before start of data"); }
                        if out.len() + len > size { return Err("output larger than index says"); }
                        let start = out.len() - back;
                        if back >= len {
                            out.extend_from_within(start..start + len);
                        } else {
                            for j in start..start + len { let c = out[j]; out.push(c); }
                        }
                    }
                }
            }
            _ => return Err("invalid block type"),
        }
        if last { break; }
    }
    if out.len() != size { return Err("output smaller than index says"); }
    Ok(())
}
