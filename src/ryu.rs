//! The shortest decimal digits of a double, by the Ryū algorithm.
//!
//! Translated to safe Rust from the `ryu` crate 1.0.23 (David Tolnay's
//! translation of Ulf Adams' C code, <https://github.com/ulfjack/ryu>, used
//! under the Apache License 2.0), `d2s` with the small tables. Rust's own
//! `{}` formatting finds the same digits about three times slower, which
//! shows on drawings that print thousands of coordinates (rough.js
//! outlines).
//!
//! Copyright 2018 Ulf Adams. Licensed under the Apache License, Version 2.0.

const DOUBLE_MANTISSA_BITS: u32 = 52;
const DOUBLE_BIAS: i32 = 1023;
const DOUBLE_POW5_INV_BITCOUNT: i32 = 125;
const DOUBLE_POW5_BITCOUNT: i32 = 125;

/// `e == 0 ? 1 : ceil(log2(5^e))`, for `0 <= e <= 3528`.
fn pow5bits(e: i32) -> i32 {
    (((e as u32 * 1_217_359) >> 19) + 1) as i32
}

/// `floor(log10(2^e))`, for `0 <= e <= 1650`.
fn log10_pow2(e: i32) -> u32 {
    (e as u32 * 78_913) >> 18
}

/// `floor(log10(5^e))`, for `0 <= e <= 2620`.
fn log10_pow5(e: i32) -> u32 {
    (e as u32 * 732_923) >> 20
}

fn pow5_factor(mut value: u64) -> u32 {
    const M_INV_5: u64 = 14_757_395_258_967_641_293; // 5 * M_INV_5 = 1 (mod 2^64)
    const N_DIV_5: u64 = 3_689_348_814_741_910_323; // 2^64 / 5
    let mut count = 0u32;
    loop {
        value = value.wrapping_mul(M_INV_5);
        if value > N_DIV_5 {
            return count;
        }
        count += 1;
    }
}

fn multiple_of_power_of_5(value: u64, p: u32) -> bool {
    pow5_factor(value) >= p
}

fn multiple_of_power_of_2(value: u64, p: u32) -> bool {
    (value & ((1u64 << p) - 1)) == 0
}

fn mul_shift_64(m: u64, mul: (u64, u64), j: u32) -> u64 {
    let b0 = u128::from(m) * u128::from(mul.0);
    let b2 = u128::from(m) * u128::from(mul.1);
    (((b0 >> 64) + b2) >> (j - 64)) as u64
}

static DOUBLE_POW5_INV_SPLIT2: [(u64, u64); 15] = [
    (1, 2305843009213693952),
    (5955668970331000884, 1784059615882449851),
    (8982663654677661702, 1380349269358112757),
    (7286864317269821294, 2135987035920910082),
    (7005857020398200553, 1652639921975621497),
    (17965325103354776697, 1278668206209430417),
    (8928596168509315048, 1978643211784836272),
    (10075671573058298858, 1530901034580419511),
    (597001226353042382, 1184477304306571148),
    (1527430471115325346, 1832889850782397517),
    (12533209867169019542, 1418129833677084982),
    (5577825024675947042, 2194449627517475473),
    (11006974540203867551, 1697873161311732311),
    (10313493231639821582, 1313665730009899186),
    (12701016819766672773, 2032799256770390445),
];

static POW5_INV_OFFSETS: [u32; 19] = [
    0x54544554, 0x04055545, 0x10041000, 0x00400414, 0x40010000, 0x41155555, 0x00000454, 0x00010044,
    0x40000000, 0x44000041, 0x50454450, 0x55550054, 0x51655554, 0x40004000, 0x01000001, 0x00010500,
    0x51515411, 0x05555554, 0x00000000,
];

static DOUBLE_POW5_SPLIT2: [(u64, u64); 13] = [
    (0, 1152921504606846976),
    (0, 1490116119384765625),
    (1032610780636961552, 1925929944387235853),
    (7910200175544436838, 1244603055572228341),
    (16941905809032713930, 1608611746708759036),
    (13024893955298202172, 2079081953128979843),
    (6607496772837067824, 1343575221513417750),
    (17332926989895652603, 1736530273035216783),
    (13037379183483547984, 2244412773384604712),
    (1605989338741628675, 1450417759929778918),
    (9630225068416591280, 1874621017369538693),
    (665883850346957067, 1211445438634777304),
    (14931890668723713708, 1565756531257009982),
];

static POW5_OFFSETS: [u32; 21] = [
    0x00000000, 0x00000000, 0x00000000, 0x00000000, 0x40000000, 0x59695995, 0x55545555, 0x56555515,
    0x41150504, 0x40555410, 0x44555145, 0x44504540, 0x45555550, 0x40004000, 0x96440440, 0x55565565,
    0x54454045, 0x40154151, 0x55559155, 0x51405555, 0x00000105,
];

static DOUBLE_POW5_TABLE: [u64; 26] = [
    1,
    5,
    25,
    125,
    625,
    3125,
    15625,
    78125,
    390625,
    1953125,
    9765625,
    48828125,
    244140625,
    1220703125,
    6103515625,
    30517578125,
    152587890625,
    762939453125,
    3814697265625,
    19073486328125,
    95367431640625,
    476837158203125,
    2384185791015625,
    11920928955078125,
    59604644775390625,
    298023223876953125,
];

/// 5^i in the form Ryū needs.
fn compute_pow5(i: u32) -> (u64, u64) {
    let len = DOUBLE_POW5_TABLE.len() as u32;
    let base = i / len;
    let base2 = base * len;
    let offset = i - base2;
    let mul = DOUBLE_POW5_SPLIT2[base as usize];
    if offset == 0 {
        return mul;
    }
    let m = DOUBLE_POW5_TABLE[offset as usize];
    let b0 = u128::from(m) * u128::from(mul.0);
    let b2 = u128::from(m) * u128::from(mul.1);
    let delta = pow5bits(i as i32) - pow5bits(base2 as i32);
    let shifted_sum = (b0 >> delta)
        + (b2 << (64 - delta))
        + u128::from((POW5_OFFSETS[(i / 16) as usize] >> ((i % 16) << 1)) & 3);
    (shifted_sum as u64, (shifted_sum >> 64) as u64)
}

/// 5^-i in the form Ryū needs.
fn compute_inv_pow5(i: u32) -> (u64, u64) {
    let len = DOUBLE_POW5_TABLE.len() as u32;
    let base = i.div_ceil(len);
    let base2 = base * len;
    let offset = base2 - i;
    let mul = DOUBLE_POW5_INV_SPLIT2[base as usize]; // 1/5^base2
    if offset == 0 {
        return mul;
    }
    let m = DOUBLE_POW5_TABLE[offset as usize]; // 5^offset
    let b0 = u128::from(m) * u128::from(mul.0 - 1);
    let b2 = u128::from(m) * u128::from(mul.1);
    let delta = pow5bits(base2 as i32) - pow5bits(i as i32);
    let shifted_sum = ((b0 >> delta) + (b2 << (64 - delta)))
        + 1
        + u128::from((POW5_INV_OFFSETS[(i / 16) as usize] >> ((i % 16) << 1)) & 3);
    (shifted_sum as u64, (shifted_sum >> 64) as u64)
}

/// The shortest `(digits, exponent)` with `digits * 10^exponent` reading
/// back as `v`, the closest to `v` when several have as few digits, for a
/// finite, nonzero `v` (its sign is ignored).
pub(crate) fn shortest(v: f64) -> (u64, i32) {
    let bits = v.to_bits();
    let ieee_mantissa = bits & ((1u64 << DOUBLE_MANTISSA_BITS) - 1);
    let ieee_exponent = ((bits >> DOUBLE_MANTISSA_BITS) & 0x7ff) as u32;
    let (e2, m2) = if ieee_exponent == 0 {
        // 2 more bits for the bounds.
        (
            1 - DOUBLE_BIAS - DOUBLE_MANTISSA_BITS as i32 - 2,
            ieee_mantissa,
        )
    } else {
        (
            ieee_exponent as i32 - DOUBLE_BIAS - DOUBLE_MANTISSA_BITS as i32 - 2,
            (1u64 << DOUBLE_MANTISSA_BITS) | ieee_mantissa,
        )
    };
    let even = (m2 & 1) == 0;
    let accept_bounds = even;

    // The interval of valid decimal representations.
    let mv = 4 * m2;
    let mm_shift = u32::from(ieee_mantissa != 0 || ieee_exponent <= 1);

    // To a decimal power base, in 128-bit arithmetic.
    let (mut vr, mut vp, mut vm);
    let e10: i32;
    let mut vm_is_trailing_zeros = false;
    let mut vr_is_trailing_zeros = false;
    if e2 >= 0 {
        let q = log10_pow2(e2) - u32::from(e2 > 3);
        e10 = q as i32;
        let k = DOUBLE_POW5_INV_BITCOUNT + pow5bits(q as i32) - 1;
        let i = (-e2 + q as i32 + k) as u32;
        let mul = compute_inv_pow5(q);
        vr = mul_shift_64(4 * m2, mul, i);
        vp = mul_shift_64(4 * m2 + 2, mul, i);
        vm = mul_shift_64(4 * m2 - 1 - u64::from(mm_shift), mul, i);
        if q <= 21 {
            // Only one of mp, mv and mm can be a multiple of 5, if any.
            let mv_mod5 = (mv as u32).wrapping_sub(5u32.wrapping_mul((mv / 5) as u32));
            if mv_mod5 == 0 {
                vr_is_trailing_zeros = multiple_of_power_of_5(mv, q);
            } else if accept_bounds {
                vm_is_trailing_zeros = multiple_of_power_of_5(mv - 1 - u64::from(mm_shift), q);
            } else {
                vp -= u64::from(multiple_of_power_of_5(mv + 2, q));
            }
        }
    } else {
        let q = log10_pow5(-e2) - u32::from(-e2 > 1);
        e10 = q as i32 + e2;
        let i = -e2 - q as i32;
        let k = pow5bits(i) - DOUBLE_POW5_BITCOUNT;
        let j = (q as i32 - k) as u32;
        let mul = compute_pow5(i as u32);
        vr = mul_shift_64(4 * m2, mul, j);
        vp = mul_shift_64(4 * m2 + 2, mul, j);
        vm = mul_shift_64(4 * m2 - 1 - u64::from(mm_shift), mul, j);
        if q <= 1 {
            // mv = 4 * m2 has at least two trailing 0 bits.
            vr_is_trailing_zeros = true;
            if accept_bounds {
                vm_is_trailing_zeros = mm_shift == 1;
            } else {
                vp -= 1;
            }
        } else if q < 63 {
            vr_is_trailing_zeros = multiple_of_power_of_2(mv, q);
        }
    }

    // The shortest representation in the interval.
    let mut removed = 0i32;
    let mut last_removed_digit = 0u8;
    let output = if vm_is_trailing_zeros || vr_is_trailing_zeros {
        // The general case (~0.7%).
        loop {
            let vp_div10 = vp / 10;
            let vm_div10 = vm / 10;
            if vp_div10 <= vm_div10 {
                break;
            }
            let vm_mod10 = (vm as u32).wrapping_sub(10u32.wrapping_mul(vm_div10 as u32));
            let vr_div10 = vr / 10;
            let vr_mod10 = (vr as u32).wrapping_sub(10u32.wrapping_mul(vr_div10 as u32));
            vm_is_trailing_zeros &= vm_mod10 == 0;
            vr_is_trailing_zeros &= last_removed_digit == 0;
            last_removed_digit = vr_mod10 as u8;
            vr = vr_div10;
            vp = vp_div10;
            vm = vm_div10;
            removed += 1;
        }
        if vm_is_trailing_zeros {
            loop {
                let vm_div10 = vm / 10;
                let vm_mod10 = (vm as u32).wrapping_sub(10u32.wrapping_mul(vm_div10 as u32));
                if vm_mod10 != 0 {
                    break;
                }
                let vp_div10 = vp / 10;
                let vr_div10 = vr / 10;
                let vr_mod10 = (vr as u32).wrapping_sub(10u32.wrapping_mul(vr_div10 as u32));
                vr_is_trailing_zeros &= last_removed_digit == 0;
                last_removed_digit = vr_mod10 as u8;
                vr = vr_div10;
                vp = vp_div10;
                vm = vm_div10;
                removed += 1;
            }
        }
        if vr_is_trailing_zeros && last_removed_digit == 5 && vr % 2 == 0 {
            // Round even if the exact number is .....50..0.
            last_removed_digit = 4;
        }
        // vr + 1 if vr is outside the bounds or must round up.
        vr + u64::from(
            (vr == vm && (!accept_bounds || !vm_is_trailing_zeros)) || last_removed_digit >= 5,
        )
    } else {
        // The common case (~99.3%).
        let mut round_up = false;
        let vp_div100 = vp / 100;
        let vm_div100 = vm / 100;
        // Two digits at a time (~86.2%).
        if vp_div100 > vm_div100 {
            let vr_div100 = vr / 100;
            let vr_mod100 = (vr as u32).wrapping_sub(100u32.wrapping_mul(vr_div100 as u32));
            round_up = vr_mod100 >= 50;
            vr = vr_div100;
            vp = vp_div100;
            vm = vm_div100;
            removed += 2;
        }
        loop {
            let vp_div10 = vp / 10;
            let vm_div10 = vm / 10;
            if vp_div10 <= vm_div10 {
                break;
            }
            let vr_div10 = vr / 10;
            let vr_mod10 = (vr as u32).wrapping_sub(10u32.wrapping_mul(vr_div10 as u32));
            round_up = vr_mod10 >= 5;
            vr = vr_div10;
            vp = vp_div10;
            vm = vm_div10;
            removed += 1;
        }
        vr + u64::from(vr == vm || round_up)
    };
    (output, e10 + removed)
}

/// The decimal digits of `n`, written right-aligned into `buf`.
#[inline]
pub(crate) fn decimal_digits(n: u64, buf: &mut [u8; 20]) -> &[u8] {
    let mut at = buf.len();
    let mut m = n;
    while m >= 100 {
        let pair = (m % 100) as usize * 2;
        m /= 100;
        at -= 2;
        buf[at..at + 2].copy_from_slice(&DIGIT_PAIRS[pair..pair + 2]);
    }
    if m >= 10 {
        let pair = m as usize * 2;
        at -= 2;
        buf[at..at + 2].copy_from_slice(&DIGIT_PAIRS[pair..pair + 2]);
    } else {
        at -= 1;
        buf[at] = b'0' + m as u8;
    }
    &buf[at..]
}

/// Appends ASCII bytes (pushed one by one: `push_str` would validate them as UTF-8).
#[inline]
pub(crate) fn push_ascii(out: &mut String, bytes: &[u8]) {
    out.reserve(bytes.len());
    for &b in bytes {
        out.push(char::from(b));
    }
}

/// Appends the decimal digits of `n` (Rust's `{}` without its formatter), two at a time from
/// [`PAIRS`].
#[inline]
pub(crate) fn push_u64(out: &mut String, n: u64) {
    // Divisions by constants for the usual sizes.
    if n < 100 {
        out.push_str(pair(n as usize, n < 10));
        return;
    }
    if n < 10_000 {
        let n = n as usize;
        out.push_str(pair(n / 100, n < 1000));
        out.push_str(pair(n % 100, false));
        return;
    }
    if n < 1_000_000 {
        let n = n as usize;
        out.push_str(pair(n / 10_000, n < 100_000));
        out.push_str(pair(n / 100 % 100, false));
        out.push_str(pair(n % 100, false));
        return;
    }
    let mut div = 100u64;
    while n / div >= 100 {
        div *= 100;
    }
    let head = (n / div) as usize;
    out.push_str(pair(head, head < 10));
    let mut rest = n % div;
    while div > 1 {
        div /= 100;
        out.push_str(pair((rest / div) as usize, false));
        rest %= div;
    }
}

/// `n` (below 100) as two digits, or as one when `short`.
#[inline]
pub(crate) fn pair(n: usize, short: bool) -> &'static str {
    &PAIRS[2 * n + usize::from(short)..2 * n + 2]
}

/// [`DIGIT_PAIRS`] as a string, checked once at compile time.
const PAIRS: &str = match std::str::from_utf8(&DIGIT_PAIRS) {
    Ok(s) => s,
    Err(_) => panic!("ASCII digits"),
};

/// Appends `n` as Rust's `{}` spells it.
#[inline]
pub(crate) fn push_i64(out: &mut String, n: i64) {
    if n < 0 {
        out.push('-');
    }
    push_u64(out, n.unsigned_abs());
}

/// A spelling [`write_plain`] wrote.
pub(crate) struct Plain {
    /// Its length in bytes.
    pub(crate) len: usize,
    /// Its digits after the leading zeros.
    pub(crate) significant: usize,
    /// Its digits after the decimal point.
    pub(crate) decimals: usize,
}

/// Writes `v` (finite, nonzero) as Rust's `{}` does, in plain notation with
/// its shortest digits, into `buf`, or returns `None` when it does not fit.
pub(crate) fn write_plain(v: f64, buf: &mut [u8]) -> Option<Plain> {
    let (mantissa, exponent) = shortest(v);
    let mut digits = [b'0'; 20];
    let digits = decimal_digits(mantissa, &mut digits);
    let n = digits.len();
    // The decimal point sits after `point` digits.
    let point = n as i32 + exponent;
    let sign = usize::from(v.is_sign_negative());
    let (len, significant, decimals) = if point <= 0 {
        let zeros = (-point) as usize;
        (2 + zeros + n, n, zeros + n)
    } else if point as usize >= n {
        (point as usize, point as usize, 0)
    } else {
        (n + 1, n, n - point as usize)
    };
    let len = sign + len;
    let out = buf.get_mut(..len)?;
    if sign == 1 {
        out[0] = b'-';
    }
    let out = &mut out[sign..];
    if point <= 0 {
        let zeros = (-point) as usize;
        out[..2 + zeros].fill(b'0');
        out[1] = b'.';
        out[2 + zeros..].copy_from_slice(digits);
    } else if point as usize >= n {
        out[..n].copy_from_slice(digits);
        out[n..].fill(b'0');
    } else {
        let point = point as usize;
        out[..point].copy_from_slice(&digits[..point]);
        out[point] = b'.';
        out[point + 1..].copy_from_slice(&digits[point..]);
    }
    Some(Plain {
        len,
        significant,
        decimals,
    })
}

/// `"00"`, `"01"`, …, `"99"`.
const DIGIT_PAIRS: [u8; 200] = {
    let mut t = [0u8; 200];
    let mut i = 0;
    while i < 100 {
        t[2 * i] = b'0' + (i / 10) as u8;
        t[2 * i + 1] = b'0' + (i % 10) as u8;
        i += 1;
    }
    t
};

#[cfg(test)]
mod tests {
    use super::write_plain;

    fn check(v: f64) {
        let mut buf = [0u8; 400];
        let plain = write_plain(v, &mut buf).unwrap();
        let len = plain.len;
        let rust = v.to_string();
        // An exact tie between two shortest spellings: Ryū rounds it to even,
        // Rust up, and `with_shortest` leaves it to `shortest_ties_even`.
        let digits = rust
            .bytes()
            .filter(u8::is_ascii_digit)
            .skip_while(|&b| b == b'0')
            .count();
        if digits >= 16 && crate::svg::may_be_tie(v, crate::svg::decimals(&rust)) {
            return;
        }
        assert_eq!(std::str::from_utf8(&buf[..len]).unwrap(), rust, "{v:e}");
        assert_eq!(plain.significant, digits, "{v:e}");
        assert_eq!(plain.decimals, crate::svg::decimals(&rust), "{v:e}");
    }

    #[test]
    fn push_u64_spells_like_display() {
        let mut n: u64 = 1;
        let mut out = String::new();
        for i in 0..2000u64 {
            for v in [i, i * 997, n, n - 1, n + 1, u64::MAX - i] {
                out.clear();
                super::push_u64(&mut out, v);
                assert_eq!(out, v.to_string());
            }
            if i % 100 == 0 && n < u64::MAX / 10 {
                n *= 10;
            }
        }
    }

    #[test]
    fn spells_like_rust_display() {
        for v in [
            0.1,
            0.5,
            1.5,
            63.125,
            -22.5,
            1e-7,
            1.5e-300,
            5e-324,
            123456789.125,
            1e21,
            1.7976931348623157e308,
            -159.91226196289062,
            82.55508422851562,
            2.2250738585072014e-308,
        ] {
            check(v);
        }
        // xorshift over every exponent, and over drawing-sized values.
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        for i in 0..400_000 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let v = if i % 2 == 0 {
                f64::from_bits(x)
            } else {
                (x >> 11) as f64 / (1u64 << 53) as f64 * 4000.0 - 2000.0
            };
            if v.is_finite() && v != 0.0 {
                check(v);
            }
        }
    }
}
