//! glibc 2.39's single-precision `sinf`, `cosf`, `tanf` and `atan2f`, which
//! Chromium's Skia calls when it builds conic arcs (mindmap cloud and bang
//! shapes, C4 cylinders). The platform libm cannot be used: glibc 2.41
//! replaced these with correctly rounded versions that differ in the last
//! bit, macOS and Windows have their own, and the arcs (and
//! so the SVG) follow those bits. On x86-64, glibc 2.39 picks the `-mfma`
//! build of `sinf`/`cosf`, so every `a + b * c` there is a fused multiply-add
//! (`mul_add` is exact on every platform). `tanf` and `atan2f` are plain
//! fdlibm float code.

// Sine polynomial, and the cosine one negated in the second entry.
// (`from_bits` is not `const` at the crate's MSRV, so the table holds bits.)
struct SinCos {
    sign: [f64; 4],
    hpi_inv: u64,
    hpi: u64,
    c: [u64; 5],
    s: [u64; 3],
}

impl SinCos {
    fn c(&self, i: usize) -> f64 {
        f64::from_bits(self.c[i])
    }

    fn s(&self, i: usize) -> f64 {
        f64::from_bits(self.s[i])
    }
}

const SINCOS: [SinCos; 2] = [
    SinCos {
        sign: [1.0, -1.0, -1.0, 1.0],
        hpi_inv: 0x4164_5F30_6DC9_C883,
        hpi: 0x3FF9_21FB_5444_2D18,
        c: [
            0x3FF0_0000_0000_0000,
            0xBFDF_FFFF_FD0C_621C,
            0x3FA5_5553_E106_8F19,
            0xBF56_C087_E89A_359D,
            0x3EF9_9343_027B_F8C3,
        ],
        s: [
            0xBFC5_5554_5995_A603,
            0x3F81_1076_0523_0BC4,
            0xBF29_94EB_3774_CF24,
        ],
    },
    SinCos {
        sign: [1.0, -1.0, -1.0, 1.0],
        hpi_inv: 0x4164_5F30_6DC9_C883,
        hpi: 0x3FF9_21FB_5444_2D18,
        c: [
            0xBFF0_0000_0000_0000,
            0x3FDF_FFFF_FD0C_621C,
            0xBFA5_5553_E106_8F19,
            0x3F56_C087_E89A_359D,
            0xBEF9_9343_027B_F8C3,
        ],
        s: [
            0xBFC5_5554_5995_A603,
            0x3F81_1076_0523_0BC4,
            0xBF29_94EB_3774_CF24,
        ],
    },
];

// 4/π to 192 bits, 8 new bits per entry.
const INV_PIO4: [u32; 24] = [
    0xa2, 0xa2f9, 0xa2f983, 0xa2f9836e, 0xf9836e4e, 0x836e4e44, 0x6e4e4415, 0x4e441529, 0x441529fc,
    0x1529fc27, 0x29fc2757, 0xfc2757d1, 0x2757d1f5, 0x57d1f534, 0xd1f534dd, 0xf534ddc0, 0x34ddc0db,
    0xddc0db62, 0xc0db6295, 0xdb629599, 0x6295993c, 0x95993c43, 0x993c4390, 0x3c439041,
];

fn abstop12(x: f32) -> u32 {
    (x.to_bits() >> 20) & 0x7ff
}

// `fused` is set for `sinf`/`cosf`, which come from the `-mfma` build, and
// clear for `tanf`, whose object is built without it.
fn reduce_fast(x: f64, p: &SinCos, fused: bool) -> (f64, i32) {
    let r = x * f64::from_bits(p.hpi_inv);
    let n = ((r as i32).wrapping_add(0x80_0000)) >> 24;
    let r = if fused {
        (-f64::from(n)).mul_add(f64::from_bits(p.hpi), x)
    } else {
        x - f64::from(n) * f64::from_bits(p.hpi)
    };
    (r, n)
}

fn reduce_large(xi: u32) -> (f64, i32) {
    let arr = &INV_PIO4[((xi >> 26) & 15) as usize..];
    let shift = (xi >> 23) & 7;
    let xi = ((xi & 0xff_ffff) | 0x80_0000) << shift;
    let res0 = u64::from(xi.wrapping_mul(arr[0]));
    let res1 = u64::from(xi) * u64::from(arr[4]);
    let res2 = u64::from(xi) * u64::from(arr[8]);
    let mut res0 = ((res2 >> 32) | (res0 << 32)).wrapping_add(res1);
    let n = res0.wrapping_add(1 << 61) >> 62;
    res0 = res0.wrapping_sub(n << 62);
    let pi63 = f64::from_bits(0x3C19_21FB_5444_2D18);
    (res0 as i64 as f64 * pi63, n as i32)
}

fn sinf_poly(x: f64, x2: f64, p: &SinCos, n: i32) -> f32 {
    if n & 1 == 0 {
        let x3 = x * x2;
        let s1 = x2.mul_add(p.s(2), p.s(1));
        let x7 = x3 * x2;
        let s = x3.mul_add(p.s(0), x);
        x7.mul_add(s1, s) as f32
    } else {
        let x4 = x2 * x2;
        let c2 = x2.mul_add(p.c(4), p.c(3));
        let c1 = x2.mul_add(p.c(1), p.c(0));
        let x6 = x4 * x2;
        let c = x4.mul_add(p.c(2), c1);
        x6.mul_add(c2, c) as f32
    }
}

fn sin_or_cos(y: f32, cos: bool) -> f32 {
    let x = f64::from(y);
    let odd = i32::from(cos);
    let top = abstop12(y);
    if top < abstop12(f32::from_bits(0x3F49_0FDB)) {
        if top < abstop12(f32::from_bits(0x3980_0000)) {
            return if cos { 1.0 } else { y };
        }
        return sinf_poly(x, x * x, &SINCOS[0], odd);
    }
    let (r, n, sign) = if top < abstop12(120.0) {
        let (r, n) = reduce_fast(x, &SINCOS[0], true);
        (r, n, 0)
    } else if top < abstop12(f32::INFINITY) {
        let (r, n) = reduce_large(y.to_bits());
        (r, n, (y.to_bits() >> 31) as i32)
    } else {
        return f32::NAN;
    };
    let q = n.wrapping_add(sign);
    let s = SINCOS[0].sign[(q & 3) as usize];
    let p = &SINCOS[usize::from(q & 2 != 0)];
    sinf_poly(r * s, r * r, p, n ^ odd)
}

pub(crate) fn sinf(x: f32) -> f32 {
    sin_or_cos(x, false)
}

pub(crate) fn cosf(x: f32) -> f32 {
    sin_or_cos(x, true)
}

pub(crate) fn tanf(x: f32) -> f32 {
    let ix = x.to_bits() & 0x7fff_ffff;
    if ix <= 0x3f49_0fda {
        return kernel_tanf(x, 0.0, 1);
    }
    if ix >= 0x7f80_0000 {
        return f32::NAN;
    }
    let (dx, n) = if abstop12(x) < abstop12(120.0) {
        reduce_fast(f64::from(x), &SINCOS[0], false)
    } else {
        let (r, n) = reduce_large(x.to_bits());
        (if x.is_sign_negative() { -r } else { r }, n)
    };
    let y0 = dx as f32;
    let y1 = (dx - f64::from(y0)) as f32;
    kernel_tanf(y0, y1, 1 - ((n & 1) << 1))
}

fn kernel_tanf(mut x: f32, mut y: f32, iy: i32) -> f32 {
    let pio4 = f32::from_bits(0x3f49_0fda);
    let pio4lo = f32::from_bits(0x3322_2168);
    const T: [u32; 13] = [
        0x3eaa_aaab,
        0x3e08_8889,
        0x3d5d_0dd1,
        0x3cb3_27a4,
        0x3c11_371f,
        0x3b6b_6916,
        0x3abe_de48,
        0x3a1a_26c8,
        0x3981_37b9,
        0x38a3_f445,
        0x3895_c07a,
        0xb79b_ae5f,
        0x37d9_5384,
    ];
    let t = |i: usize| f32::from_bits(T[i]);
    let hx = x.to_bits() as i32;
    let ix = hx & 0x7fff_ffff;
    if ix < 0x3900_0000 && x as i32 == 0 {
        if (ix | (iy + 1)) == 0 {
            return 1.0 / x.abs();
        }
        return if iy == 1 { x } else { -1.0 / x };
    }
    if ix >= 0x3f2c_a140 {
        if hx < 0 {
            x = -x;
            y = -y;
        }
        let z = pio4 - x;
        let w = pio4lo - y;
        x = z + w;
        y = 0.0;
        if x.abs() < f32::from_bits(0x3900_0000) {
            return (1 - ((hx >> 30) & 2)) as f32 * iy as f32 * (1.0 - 2.0 * iy as f32 * x);
        }
    }
    let z = x * x;
    let w = z * z;
    let mut r = t(1) + w * (t(3) + w * (t(5) + w * (t(7) + w * (t(9) + w * t(11)))));
    let v = z * (t(2) + w * (t(4) + w * (t(6) + w * (t(8) + w * (t(10) + w * t(12))))));
    let s = z * x;
    r = y + z * (s * (r + v) + y);
    r += t(0) * s;
    let w = x + r;
    if ix >= 0x3f2c_a140 {
        let v = iy as f32;
        return (1 - ((hx >> 30) & 2)) as f32 * (v - 2.0 * (x - (w * w / (w + v) - r)));
    }
    if iy == 1 {
        return w;
    }
    let z = f32::from_bits(w.to_bits() & 0xffff_f000);
    let v = r - (z - x);
    let a = -1.0 / w;
    let t = f32::from_bits(a.to_bits() & 0xffff_f000);
    let s = 1.0 + t * z;
    t + a * (s + t * v)
}

fn atanf(x: f32) -> f32 {
    const ATANHI: [u32; 4] = [0x3eed_6338, 0x3f49_0fda, 0x3f7b_985e, 0x3fc9_0fda];
    const ATANLO: [u32; 4] = [0x31ac_3769, 0x3322_2168, 0x3314_0fb4, 0x33a2_2168];
    const AT: [u32; 11] = [
        // The comment in glibc says 0x3eaaaaaa, but the decimal literal the
        // compiler reads rounds to 0x3eaaaaab.
        0x3eaa_aaab,
        0xbe4c_cccd,
        0x3e12_4925,
        0xbde3_8e38,
        0x3dba_2e6e,
        0xbd9d_8795,
        0x3d88_6b35,
        0xbd6e_f16b,
        0x3d4b_da59,
        0xbd15_a221,
        0x3c85_69d7,
    ];
    let at = |i: usize| f32::from_bits(AT[i]);
    let hx = x.to_bits() as i32;
    let ix = hx & 0x7fff_ffff;
    let hi = |i: usize| f32::from_bits(ATANHI[i]);
    let lo = |i: usize| f32::from_bits(ATANLO[i]);
    if ix >= 0x4c00_0000 {
        if ix > 0x7f80_0000 {
            return x + x;
        }
        return if hx > 0 {
            hi(3) + lo(3)
        } else {
            -hi(3) - lo(3)
        };
    }
    let (id, x) = if ix < 0x3ee0_0000 {
        if ix < 0x3100_0000 {
            return x;
        }
        (None, x)
    } else {
        let x = x.abs();
        if ix < 0x3f98_0000 {
            if ix < 0x3f30_0000 {
                (Some(0), (2.0 * x - 1.0) / (2.0 + x))
            } else {
                (Some(1), (x - 1.0) / (x + 1.0))
            }
        } else if ix < 0x401c_0000 {
            (Some(2), (x - 1.5) / (1.0 + 1.5 * x))
        } else {
            (Some(3), -1.0 / x)
        }
    };
    let z = x * x;
    let w = z * z;
    let s1 = z * (at(0) + w * (at(2) + w * (at(4) + w * (at(6) + w * (at(8) + w * at(10))))));
    let s2 = w * (at(1) + w * (at(3) + w * (at(5) + w * (at(7) + w * at(9)))));
    match id {
        None => x - x * (s1 + s2),
        Some(i) => {
            let z = hi(i) - ((x * (s1 + s2) - lo(i)) - x);
            if hx < 0 {
                -z
            } else {
                z
            }
        }
    }
}

pub(crate) fn atan2f(y: f32, x: f32) -> f32 {
    let pi_o_4 = f32::from_bits(0x3f49_0fdb);
    let pi_o_2 = f32::from_bits(0x3fc9_0fdb);
    let pi = f32::from_bits(0x4049_0fdb);
    let pi_lo = f32::from_bits(0xb3bb_bd2e);
    let hx = x.to_bits() as i32;
    let ix = hx & 0x7fff_ffff;
    let hy = y.to_bits() as i32;
    let iy = hy & 0x7fff_ffff;
    if ix > 0x7f80_0000 || iy > 0x7f80_0000 {
        return x + y;
    }
    if hx == 0x3f80_0000 {
        return atanf(y);
    }
    let m = ((hy >> 31) & 1) | ((hx >> 30) & 2);
    if iy == 0 {
        return match m {
            0 | 1 => y,
            2 => pi,
            _ => -pi,
        };
    }
    if ix == 0 {
        return if hy < 0 { -pi_o_2 } else { pi_o_2 };
    }
    if ix == 0x7f80_0000 {
        return if iy == 0x7f80_0000 {
            match m {
                0 => pi_o_4,
                1 => -pi_o_4,
                2 => 3.0 * pi_o_4,
                _ => -3.0 * pi_o_4,
            }
        } else {
            match m {
                0 => 0.0,
                1 => -0.0,
                2 => pi,
                _ => -pi,
            }
        };
    }
    if iy == 0x7f80_0000 {
        return if hy < 0 { -pi_o_2 } else { pi_o_2 };
    }
    let k = (iy - ix) >> 23;
    let z = if k > 60 {
        pi_o_2 + 0.5 * pi_lo
    } else if hx < 0 && k < -60 {
        0.0
    } else {
        atanf((y / x).abs())
    };
    match m {
        0 => z,
        1 => -z,
        2 => pi - (z - pi_lo),
        _ => (z - pi_lo) - pi,
    }
}
