//! Real implementations of the few libm functions Skyward uses, linked
//! into the binary under their C names.
//!
//! The recovery ramdisk of vivo's PD2314 ships a `/system/lib64/libm.so`
//! whose every function is a bare `ret`: each one returns its first
//! argument untouched. `exp(1.0)` comes back as `1.0`, `log(5.0)` as `5.0`,
//! `pow(2.0, 3.0)` as `2.0`. The brightness scale's exponential half then
//! runs as a straight line (its top is only 0.24 of the panel instead of
//! 1.0), the slider's inverse is wrong, and the springs, flings and blurs
//! that ease with `exp` or `ln` do not ease.
//!
//! These definitions satisfy every `exp@plt` and friends the linker would
//! otherwise bind to that stub library, so the binary calls nothing from
//! it. The maths is the ordinary fdlibm-style range reduction and
//! polynomials, well inside a couple of ulps for doubles and exact for the
//! single-precision wrappers, far more than a UI needs.

use std::f64::consts::{FRAC_PI_2, PI};

/// Round to nearest integer, ties away from zero, for |x| < 2^51.
fn nearest(x: f64) -> f64 {
    let magic = 6755399441055744.0; // 1.5 * 2^52
    (x + magic) - magic
}

const LOG2E: f64 = 1.4426950408889634;
const LN2_HI: f64 = 6.93147180369123816490e-01;
const LN2_LO: f64 = 1.90821492927058770002e-10;

/// e raised to `x`.
pub fn exp_f64(x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    if x > 709.782712893384 {
        return f64::INFINITY;
    }
    if x < -745.1332191019412 {
        return 0.0;
    }
    let k = nearest(x * LOG2E) as i32;
    let kf = k as f64;
    let r = (x - kf * LN2_HI) - kf * LN2_LO;
    let p = 1.0
        + r * (1.0
            + r * (1.0 / 2.0
                + r * (1.0 / 6.0
                    + r * (1.0 / 24.0
                        + r * (1.0 / 120.0
                            + r * (1.0 / 720.0
                                + r * (1.0 / 5040.0
                                    + r * (1.0 / 40320.0
                                        + r * (1.0 / 362880.0
                                            + r * (1.0 / 3628800.0
                                                + r * (1.0 / 39916800.0
                                                    + r * (1.0 / 479001600.0 + r * (1.0 / 6227020800.0)))))))))))));
    scale_by_pow2(p, k)
}

/// `x * 2^k`, handling subnormal results.
fn scale_by_pow2(mut x: f64, mut k: i32) -> f64 {
    const TWO_1023: f64 = f64::from_bits(0x7fe0_0000_0000_0000);
    const TWO_M1022: f64 = f64::from_bits(0x0010_0000_0000_0000);
    while k > 1023 {
        x *= TWO_1023;
        k -= 1023;
    }
    while k < -1022 {
        x *= TWO_M1022;
        k += 1022;
    }
    x * f64::from_bits(((k + 1023) as u64) << 52)
}

/// Natural logarithm of `x`.
pub fn log_f64(x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    if x < 0.0 {
        return f64::NAN;
    }
    if x == 0.0 {
        return f64::NEG_INFINITY;
    }
    if x.is_infinite() {
        return x;
    }
    let (mut m, mut e) = (x, 0i32);
    // Bring subnormals into the normal range first.
    if x < f64::MIN_POSITIVE {
        m = x * f64::from_bits(0x4340_0000_0000_0000); // 2^54
        e -= 54;
    }
    let bits = m.to_bits();
    e += ((bits >> 52) & 0x7ff) as i32 - 1023;
    m = f64::from_bits((bits & 0x000f_ffff_ffff_ffff) | 0x3ff0_0000_0000_0000);
    // m in [sqrt(1/2), sqrt(2)) so that t = (m-1)/(m+1) is at most 0.1716.
    if m > std::f64::consts::SQRT_2 {
        m *= 0.5;
        e += 1;
    }
    let t = (m - 1.0) / (m + 1.0);
    let z = t * t;
    let poly = 1.0
        + z * (1.0 / 3.0
            + z * (1.0 / 5.0
                + z * (1.0 / 7.0
                    + z * (1.0 / 9.0
                        + z * (1.0 / 11.0
                            + z * (1.0 / 13.0
                                + z * (1.0 / 15.0
                                    + z * (1.0 / 17.0
                                        + z * (1.0 / 19.0
                                            + z * (1.0 / 21.0 + z * (1.0 / 23.0)))))))))));
    let ef = e as f64;
    let lm = 2.0 * t * poly;
    ef * LN2_HI + (ef * LN2_LO + lm)
}

/// `x` raised to `y`.
pub fn pow_f64(x: f64, y: f64) -> f64 {
    if y == 0.0 {
        return 1.0;
    }
    if x == 1.0 || y == 1.0 {
        return x;
    }
    if x.is_nan() || y.is_nan() {
        return f64::NAN;
    }
    if x == 0.0 {
        let odd = y.abs() < 9.2e18 && y == (y as i64) as f64 && (y as i64) & 1 == 1;
        let negative = x.is_sign_negative() && odd;
        return if y > 0.0 {
            if negative { -0.0 } else { 0.0 }
        } else if negative {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    if x < 0.0 {
        if !(y.abs() < 9.2e18) || y != (y as i64) as f64 {
            return f64::NAN;
        }
        let sign = if (y as i64) & 1 == 1 { -1.0 } else { 1.0 };
        return sign * pow_f64(-x, y);
    }
    if x.is_infinite() {
        return if y > 0.0 { f64::INFINITY } else { 0.0 };
    }
    if y.is_infinite() {
        return if x > 1.0 {
            if y > 0.0 { f64::INFINITY } else { 0.0 }
        } else if y > 0.0 {
            0.0
        } else {
            f64::INFINITY
        };
    }
    exp_f64(y * log_f64(x))
}

const PIO2_1: f64 = 1.57079632673412561417e+00;
const PIO2_1T: f64 = 6.07710050650619224932e-11;

/// Range reduction for the trigonometric kernels: `x` becomes `r` in
/// [-pi/4, pi/4] with `x = k * pi/2 + r`, returning `(r, k)`. The two-part
/// pi/2 keeps `r` accurate for arguments up to millions.
fn reduce_pi2(x: f64) -> (f64, i64) {
    let k = nearest(x * (2.0 / PI)) as i64;
    let kf = k as f64;
    let r = (x - kf * PIO2_1) - kf * PIO2_1T;
    (r, k)
}

fn sin_kernel(r: f64) -> f64 {
    const S1: f64 = -1.66666666666666324348e-01;
    const S2: f64 = 8.33333333332248946124e-03;
    const S3: f64 = -1.98412698298579493134e-04;
    const S4: f64 = 2.75573137070700676789e-06;
    const S5: f64 = -2.50507602534068634195e-08;
    const S6: f64 = 1.58969099521155010221e-10;
    let z = r * r;
    r + r * z * (S1 + z * (S2 + z * (S3 + z * (S4 + z * (S5 + z * S6)))))
}

fn cos_kernel(r: f64) -> f64 {
    const C1: f64 = 4.16666666666666019037e-02;
    const C2: f64 = -1.38888888888741095749e-03;
    const C3: f64 = 2.48015872894767294178e-05;
    const C4: f64 = -2.75573143513906633035e-07;
    const C5: f64 = 2.08757232129817482790e-09;
    const C6: f64 = -1.13596475577881948265e-11;
    let z = r * r;
    1.0 - 0.5 * z + z * z * (C1 + z * (C2 + z * (C3 + z * (C4 + z * (C5 + z * C6)))))
}

/// Sine and cosine of `x` together.
pub fn sincos_f64(x: f64) -> (f64, f64) {
    if x.is_nan() || x.is_infinite() {
        return (f64::NAN, f64::NAN);
    }
    let (r, k) = reduce_pi2(x);
    let (s, c) = (sin_kernel(r), cos_kernel(r));
    match k.rem_euclid(4) {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    }
}

pub fn sin_f64(x: f64) -> f64 {
    if x.is_nan() || x.is_infinite() {
        return f64::NAN;
    }
    let (r, k) = reduce_pi2(x);
    match k.rem_euclid(4) {
        0 => sin_kernel(r),
        1 => cos_kernel(r),
        2 => -sin_kernel(r),
        _ => -cos_kernel(r),
    }
}

pub fn cos_f64(x: f64) -> f64 {
    if x.is_nan() || x.is_infinite() {
        return f64::NAN;
    }
    let (r, k) = reduce_pi2(x);
    match k.rem_euclid(4) {
        0 => cos_kernel(r),
        1 => -sin_kernel(r),
        2 => -cos_kernel(r),
        _ => sin_kernel(r),
    }
}

pub fn tan_f64(x: f64) -> f64 {
    let (s, c) = sincos_f64(x);
    s / c
}

/// Arctangent of `x`.
pub fn atan_f64(x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    let sign = if x.is_sign_negative() { -1.0 } else { 1.0 };
    let a = x.abs();
    const ATAN_HALF: f64 = 0.4636476090008061;
    const ATAN_3_2: f64 = 0.982793723247329;
    let r = if a > 2.4375 {
        FRAC_PI_2 - atan_small(1.0 / a)
    } else if a >= 1.1875 {
        ATAN_3_2 + atan_small((a - 1.5) / (1.0 + 1.5 * a))
    } else if a >= 0.6875 {
        PI / 4.0 + atan_small((a - 1.0) / (a + 1.0))
    } else if a >= 0.4375 {
        ATAN_HALF + atan_small((2.0 * a - 1.0) / (2.0 + a))
    } else {
        atan_small(a)
    };
    sign * r
}

/// Arctangent of `x` for |x| up to 0.44: a minimax polynomial for atan.
fn atan_small(x: f64) -> f64 {
    let z = x * x;
    let w = z * z;
    let s1 = z * (3.33333333333329318027e-01
        + w * (1.42857142725034663711e-01
            + w * (9.09088713343650656196e-02
                + w * (6.66107313738753120669e-02
                    + w * (4.97687799461593236017e-02 + w * 1.62858201153657823623e-02)))));
    let s2 = w * (-1.99999999998764832476e-01
        + w * (-1.11111104054623557880e-01
            + w * (-7.69187620504482999495e-02
                + w * (-5.83357013379057348645e-02 + w * -3.65315727442169155270e-02))));
    x - x * (s1 + s2)
}

/// Angle of the point `(x, y)`, in [-pi, pi].
pub fn atan2_f64(y: f64, x: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        return f64::NAN;
    }
    if x == 0.0 {
        if y > 0.0 {
            return FRAC_PI_2;
        }
        if y < 0.0 {
            return -FRAC_PI_2;
        }
        return if x.is_sign_negative() { PI } else { 0.0 };
    }
    let a = atan_f64(y / x);
    if x > 0.0 {
        a
    } else if y >= 0.0 {
        a + PI
    } else {
        a - PI
    }
}

/// Arc cosine of `x`, in [0, pi].
pub fn acos_f64(x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    if x > 1.0 || x < -1.0 {
        return f64::NAN;
    }
    atan2_f64((1.0 - x * x).max(0.0).sqrt(), x)
}

// The C entry points the linker binds the rest of the binary's calls to.
// Left out when building the tests so they can compare against the host's
// own (working) libm.
#[cfg(not(test))]
mod shims {
    use super::*;

    #[unsafe(no_mangle)]
    pub extern "C" fn exp(x: f64) -> f64 {
        exp_f64(x)
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn expf(x: f32) -> f32 {
        exp_f64(x as f64) as f32
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn log(x: f64) -> f64 {
        log_f64(x)
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn logf(x: f32) -> f32 {
        log_f64(x as f64) as f32
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn pow(x: f64, y: f64) -> f64 {
        pow_f64(x, y)
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn powf(x: f32, y: f32) -> f32 {
        pow_f64(x as f64, y as f64) as f32
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn sin(x: f64) -> f64 {
        sin_f64(x)
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn sinf(x: f32) -> f32 {
        sin_f64(x as f64) as f32
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn cos(x: f64) -> f64 {
        cos_f64(x)
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn cosf(x: f32) -> f32 {
        cos_f64(x as f64) as f32
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn tan(x: f64) -> f64 {
        tan_f64(x)
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn atan2(y: f64, x: f64) -> f64 {
        atan2_f64(y, x)
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn atan2f(y: f32, x: f32) -> f32 {
        atan2_f64(y as f64, x as f64) as f32
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn acos(x: f64) -> f64 {
        acos_f64(x)
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn acosf(x: f32) -> f32 {
        acos_f64(x as f64) as f32
    }
    #[unsafe(no_mangle)]
    pub extern "C" fn hypotf(x: f32, y: f32) -> f32 {
        let (a, b) = ((x as f64).abs(), (y as f64).abs());
        let (m, n) = if a >= b { (a, b) } else { (b, a) };
        if m == 0.0 || m.is_infinite() {
            return m as f32;
        }
        let r = n / m;
        (m * (1.0 + r * r).sqrt()) as f32
    }
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn sincos(x: f64, s: *mut f64, c: *mut f64) {
        let (sv, cv) = sincos_f64(x);
        *s = sv;
        *c = cv;
    }
    #[unsafe(no_mangle)]
    pub unsafe extern "C" fn sincosf(x: f32, s: *mut f32, c: *mut f32) {
        let (sv, cv) = sincos_f64(x as f64);
        *s = sv as f32;
        *c = cv as f32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exp_matches_std() {
        let mut worst = 0.0f64;
        let mut x = -700.0;
        while x < 700.0 {
            let (a, b) = (exp_f64(x), x.exp());
            let rel = ((a - b) / b).abs();
            worst = worst.max(rel);
            assert!(rel < 1e-13, "exp({x}) = {a} std {b}");
            x += 0.37;
        }
        for &(x, want) in &[(0.0, 1.0), (1.0, std::f64::consts::E), (-1.0, 1.0 / std::f64::consts::E)] {
            assert!((exp_f64(x) - want).abs() < 1e-15);
        }
        assert_eq!(exp_f64(1000.0), f64::INFINITY);
        assert_eq!(exp_f64(-1000.0), 0.0);
    }

    #[test]
    fn log_matches_std() {
        let mut x = 1e-300;
        while x < 1e300 {
            let (a, b) = (log_f64(x), x.ln());
            let err = (a - b).abs();
            assert!(err < 1e-12 * (1.0 + b.abs()), "log({x}) = {a} std {b}");
            x *= 7.3;
        }
        for x in [0.5, 0.75, 1.0, 1.2, 1.4142135, std::f64::consts::E, 10.0, 2047.0] {
            assert!((log_f64(x) - x.ln()).abs() < 1e-13, "log({x})");
        }
    }

    #[test]
    fn pow_matches_std() {
        for &x in &[0.1f64, 0.5, 1.0, 2.0, 2.4, 10.0, 2047.0] {
            for &y in &[-2.0f64, -0.5, 0.0, 0.3, 0.5, 1.0, 2.0, 3.0, 5.0] {
                let (a, b) = (pow_f64(x, y), x.powf(y));
                assert!(((a - b) / b).abs() < 1e-12, "pow({x}, {y}) = {a} std {b}");
            }
        }
        assert!((pow_f64(-2.0, 3.0) + 8.0).abs() < 1e-12);
        assert!((pow_f64(3.0, 2.0) - 9.0).abs() < 1e-12);
        assert!(pow_f64(-2.0, 0.5).is_nan());
    }

    #[test]
    fn trig_and_atan_match_std() {
        let mut x = -20.0;
        while x < 20.0 {
            assert!((sin_f64(x) - x.sin()).abs() < 1e-14 * (1.0 + x.abs()), "sin({x})");
            assert!((cos_f64(x) - x.cos()).abs() < 1e-14 * (1.0 + x.abs()), "cos({x})");
            let (s, c) = sincos_f64(x);
            assert!((s - x.sin()).abs() < 1e-14 * (1.0 + x.abs()) && (c - x.cos()).abs() < 1e-14 * (1.0 + x.abs()));
            let (y, w) = (atan2_f64(x, 1.7), x.atan2(1.7));
            assert!((y - w).abs() < 1e-13, "atan2({x}, 1.7) = {y} std {w}");
            x += 0.11;
        }
        for x in [-1.0, -0.7, -0.3, 0.0, 0.2, 0.5, 0.8, 1.0] {
            assert!((acos_f64(x) - x.acos()).abs() < 1e-13, "acos({x})");
        }
    }

    #[test]
    fn the_brightness_curve_tops_out_at_the_panel_maximum() {
        // What the panel saw before the shims: exp is the identity.
        let broken = |place: f64| {
            let light = if place <= 0.5 { (place * 2.0).powi(2) } else { (place - 0.55991073) / 0.17883277 + 0.28466892 };
            (0.02 + 0.98 * (light / 12.0).min(1.0)) as f32
        };
        let fixed = |place: f64| {
            let light = if place <= 0.5 { (place * 2.0).powi(2) } else { exp_f64((place - 0.55991073) / 0.17883277) + 0.28466892 };
            (0.02 + 0.98 * (light / 12.0).min(1.0)) as f32
        };
        assert!((broken(1.0) - 0.244).abs() < 1e-3, "the stubbed scale reached {} of the panel", broken(1.0));
        assert_eq!(fixed(1.0), 1.0);
        let mut p = 0.0;
        while p <= 1.0 {
            assert!(fixed(p) >= broken(p) - 1e-6);
            p += 0.01;
        }
    }
}
