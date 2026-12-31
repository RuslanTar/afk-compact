//! watchexport/inflate: raw DEFLATE (RFC 1951), read only: `report verify` reads the zips a Perl helper
//! wrote. It takes and refuses what zlib does, and never makes more bytes than it was told to expect.

/// No valid stream, or more bytes than expected.
#[derive(Debug, PartialEq, Eq)]
pub struct Bad;

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    held: u32,
    n: u32,
}

impl Bits<'_> {
    fn take(&mut self, n: u32) -> Result<u32, Bad> {
        while self.n < n {
            let b = *self.data.get(self.at).ok_or(Bad)?;
            self.at += 1;
            self.held |= u32::from(b) << self.n;
            self.n += 8;
        }
        let v = self.held & ((1 << n) - 1);
        self.held >>= n;
        self.n -= n;
        Ok(v)
    }

    /// The bytes of a stored block: the rest of the current byte is skipped.
    fn stored(&mut self) -> Result<&[u8], Bad> {
        (self.held, self.n) = (0, 0);
        let head = self.data.get(self.at..self.at + 4).ok_or(Bad)?;
        let len = u16::from_le_bytes([head[0], head[1]]);
        if len != !u16::from_le_bytes([head[2], head[3]]) {
            return Err(Bad);
        }
        let from = self.at + 4;
        let body = self.data.get(from..from + usize::from(len)).ok_or(Bad)?;
        self.at = from + body.len();
        Ok(body)
    }
}

const MAX_BITS: usize = 15;

/// A canonical Huffman code: how many codes each length has, and the symbols in code order.
struct Code {
    count: [u16; MAX_BITS + 1],
    symbols: Vec<u16>,
}

impl Code {
    /// zlib's inflate_table rules: no code may be over-subscribed, and an incomplete one is taken only
    /// when `loose` (a code of lengths or distances) holds at most one code, of one bit.
    fn new(lengths: &[u8], loose: bool) -> Result<Code, Bad> {
        let mut count = [0u16; MAX_BITS + 1];
        for l in lengths {
            count[usize::from(*l)] += 1;
        }
        count[0] = 0;
        let mut left = 1i32;
        for c in &count[1..] {
            left = (left << 1) - i32::from(*c);
            if left < 0 {
                return Err(Bad);
            }
        }
        let used: u16 = count.iter().sum();
        if left > 0 && used > 0 && !(loose && used == count[1]) {
            return Err(Bad);
        }
        if used == 0 && !loose {
            return Err(Bad);
        }
        let mut next = [0usize; MAX_BITS + 2];
        for (i, c) in count.iter().enumerate() {
            next[i + 1] = next[i] + usize::from(*c);
        }
        let mut symbols = vec![0; usize::from(used)];
        for (s, l) in lengths.iter().enumerate().filter(|(_, l)| **l > 0) {
            let at = &mut next[usize::from(*l)];
            symbols[*at] = s as u16;
            *at += 1;
        }
        Ok(Code { count, symbols })
    }

    fn read(&self, bits: &mut Bits) -> Result<u16, Bad> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for c in &self.count[1..] {
            code |= bits.take(1)? as i32;
            let c = i32::from(*c);
            if code - first < c {
                return Ok(self.symbols[(index + code - first) as usize]);
            }
            index += c;
            first = (first + c) << 1;
            code <<= 1;
        }
        Err(Bad)
    }
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const LENGTHS_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

fn fixed() -> Result<(Code, Code), Bad> {
    let mut l = [8u8; 288];
    l[144..256].fill(9);
    l[256..280].fill(7);
    Ok((Code::new(&l, false)?, Code::new(&[5; 32], false)?))
}

/// A dynamic block's two codes.
fn dynamic(bits: &mut Bits) -> Result<(Code, Code), Bad> {
    let lit = bits.take(5)? as usize + 257;
    let dist = bits.take(5)? as usize + 1;
    let n = bits.take(4)? as usize + 4;
    if lit > 286 || dist > 30 {
        return Err(Bad);
    }
    let mut own = [0u8; 19];
    for i in &LENGTHS_ORDER[..n] {
        own[*i] = bits.take(3)? as u8;
    }
    let code = Code::new(&own, false)?;
    let mut l: Vec<u8> = Vec::with_capacity(lit + dist);
    while l.len() < lit + dist {
        let (value, times) = match code.read(bits)? {
            s @ 0..=15 => (s as u8, 1),
            16 => (*l.last().ok_or(Bad)?, 3 + bits.take(2)?),
            17 => (0, 3 + bits.take(3)?),
            _ => (0, 11 + bits.take(7)?),
        };
        l.extend(std::iter::repeat_n(value, times as usize));
    }
    // a repeat past the end, or no code for the block's end
    if l.len() > lit + dist || l[256] == 0 {
        return Err(Bad);
    }
    Ok((Code::new(&l[..lit], true)?, Code::new(&l[lit..], true)?))
}

/// The bytes of a raw deflate stream, at most `max` of them; what follows the stream is not looked at.
pub fn inflate(data: &[u8], max: usize) -> Result<Vec<u8>, Bad> {
    let mut bits = Bits {
        data,
        at: 0,
        held: 0,
        n: 0,
    };
    let mut out: Vec<u8> = Vec::new();
    loop {
        let last = bits.take(1)? == 1;
        let (lit, dist) = match bits.take(2)? {
            0 => {
                let body = bits.stored()?;
                if body.len() > max - out.len() {
                    return Err(Bad);
                }
                out.extend_from_slice(body);
                if last {
                    return Ok(out);
                }
                continue;
            }
            1 => fixed()?,
            2 => dynamic(&mut bits)?,
            _ => return Err(Bad),
        };
        loop {
            let s = usize::from(lit.read(&mut bits)?);
            if s == 256 {
                break;
            }
            if s < 256 {
                if out.len() == max {
                    return Err(Bad);
                }
                out.push(s as u8);
                continue;
            }
            let (base, extra) = (LEN_BASE.get(s - 257), LEN_EXTRA.get(s - 257));
            let (Some(base), Some(extra)) = (base, extra) else {
                return Err(Bad);
            };
            let len = usize::from(*base) + bits.take(u32::from(*extra))? as usize;
            let d = usize::from(dist.read(&mut bits)?);
            let (Some(base), Some(extra)) = (DIST_BASE.get(d), DIST_EXTRA.get(d)) else {
                return Err(Bad);
            };
            let back = usize::from(*base) + bits.take(u32::from(*extra))? as usize;
            if back > out.len() || len > max - out.len() {
                return Err(Bad);
            }
            for _ in 0..len {
                out.push(out[out.len() - back]);
            }
        }
        if last {
            return Ok(out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Streams of every block type, whole and with a bit changed or the end cut, read as Perl's
    /// bundle.pm reads them.
    #[cfg(unix)]
    #[test]
    fn streams_as_perl_reads_them() {
        const STREAMS: &str = r#"
            use strict; use warnings;
            my ($lib) = @ARGV;
            unshift @INC, $lib;
            require testgate; require watch::bundle; require IO::Compress::RawDeflate;
            IO::Compress::RawDeflate->import(qw(:strategy));
            my $seed = 7;
            my $draw = sub { $seed = ($seed * 1103515245 + 12345) & 0x7fffffff; return ($seed >> 8) % $_[0] };
            my @text = ('', 'a', 'a' x 5000, join('', map { chr $draw->(256) } 1 .. 3000),
                join('', map { "{\"ev\":\"row\",\"n\":" . $draw->(99) . "}\n" } 1 .. 900));
            for my $t (@text) {
                for my $o ([0, 0], [1, 0], [9, 0], [9, 2], [9, 3], [9, 4]) {
                    my $z = '';
                    IO::Compress::RawDeflate::rawdeflate(\$t => \$z, -Level => $o->[0], -Strategy => $o->[1]) or die;
                    for my $k (0 .. 40) {
                        my $b = $z;
                        if ($k > 30) { $b = substr $b, 0, $draw->(1 + length $b) }
                        elsif ($k) { vec($b, $draw->(8 * ($k > 15 || length $b < 40 ? length $b : 40)), 1) ^= 1 }
                        $b .= 'tail' if $k % 7 == 6;
                        my $max = length($t) + ($k % 5 == 4 ? -1 : 0);
                        next if $max < 0;
                        my $r = watch::bundle::_inflate($b, $max);
                        print join(' ', $max, unpack('H*', $b) . '.', defined $r ? unpack('H*', $r) . '.' : 'none'), "\n";
                    }
                }
            }
        "#;
        let lib = crate::testkit::repo_dir().join("plugin/helper/lib");
        let mut c = std::process::Command::new("perl");
        let o = c.arg("-e").arg(STREAMS).arg(lib).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let bytes = |h: &str| -> Option<Vec<u8>> {
            let h = h.strip_suffix('.')?.as_bytes();
            let n = |c: u8| (c as char).to_digit(16).unwrap() as u8;
            Some(h.chunks(2).map(|c| n(c[0]) << 4 | n(c[1])).collect())
        };
        let (mut good, mut bad, mut wrong) = (0, 0, Vec::new());
        for l in String::from_utf8(o.stdout).unwrap().lines() {
            let f: Vec<&str> = l.split(' ').collect();
            let want = bytes(f[2]);
            let got = inflate(&bytes(f[1]).unwrap(), f[0].parse().unwrap()).ok();
            if want.is_some() {
                good += 1;
            } else {
                bad += 1;
            }
            if got != want {
                let len = |x: &Option<Vec<u8>>| x.as_ref().map(Vec::len);
                wrong.push(format!(
                    "{} {} {:?} {:?}",
                    f[0],
                    &f[1][..f[1].len().min(60)],
                    len(&got),
                    len(&want)
                ));
            }
        }
        assert!(good > 200 && bad > 200, "{good} good, {bad} bad");
        assert!(
            wrong.is_empty(),
            "{} of {}\n{}",
            wrong.len(),
            good + bad,
            wrong.join("\n")
        );
    }

    #[test]
    fn small_streams() {
        assert_eq!(inflate(&[3, 0], 0), Ok(vec![]));
        assert_eq!(
            inflate(&[1, 2, 0, 0xfd, 0xff, b'h', b'i'], 2),
            Ok(b"hi".to_vec())
        );
        assert_eq!(inflate(&[1, 2, 0, 0xfd, 0xff, b'h', b'i'], 1), Err(Bad));
        assert_eq!(inflate(&[1, 2, 0, 0xfd, 0xfe, b'h', b'i'], 2), Err(Bad));
        // "aaaaaaaaaa" with the fixed code: a literal and a copy of it
        assert_eq!(
            inflate(&[0x4b, 0x84, 0x03, 0x00], 10),
            Ok(b"aaaaaaaaaa".to_vec())
        );
        assert_eq!(inflate(&[0x4b, 0x84, 0x03, 0x00], 9), Err(Bad));
        assert_eq!(inflate(&[0x4b, 0x84], 10), Err(Bad));
        assert_eq!(inflate(&[], 10), Err(Bad));
        assert_eq!(inflate(&[7], 10), Err(Bad));
    }
}
