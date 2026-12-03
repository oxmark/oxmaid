//! Trigonometry with the bits Chromium produces, whatever the platform libm.
//!
//! Mermaid computes geometry in JavaScript (V8's correctly rounded `Math`
//! functions, see `crate::jsmath`) and Chromium measures paths with Skia's
//! `float` math (glibc's, see `crate::libm32`). The platform libm differs
//! from both in the last bits on macOS and Windows, and those bits can reach
//! the printed SVG, so every renderer goes through this trait instead.

pub(crate) trait BrowserMath: Sized {
    fn browser_sin(self) -> Self;
    fn browser_cos(self) -> Self;
    fn browser_atan2(self, x: Self) -> Self;
}

impl BrowserMath for f64 {
    fn browser_sin(self) -> f64 {
        crate::jsmath::sin(self)
    }
    fn browser_cos(self) -> f64 {
        crate::jsmath::cos(self)
    }
    fn browser_atan2(self, x: f64) -> f64 {
        crate::jsmath::atan2(self, x)
    }
}

impl BrowserMath for f32 {
    fn browser_sin(self) -> f32 {
        crate::libm32::sinf(self)
    }
    fn browser_cos(self) -> f32 {
        crate::libm32::cosf(self)
    }
    fn browser_atan2(self, x: f32) -> f32 {
        crate::libm32::atan2f(self, x)
    }
}

/// `Math.acos`, `Math.asin` and `Math.atan` of V8.
pub(crate) trait BrowserMath64 {
    fn browser_acos(self) -> f64;
    fn browser_asin(self) -> f64;
    fn browser_atan(self) -> f64;
}

impl BrowserMath64 for f64 {
    fn browser_acos(self) -> f64 {
        crate::jsmath::acos(self)
    }
    fn browser_asin(self) -> f64 {
        crate::jsmath::asin(self)
    }
    fn browser_atan(self) -> f64 {
        // atan y = atan2(y, 1), and both round the same exact value.
        crate::jsmath::atan2(self, 1.0)
    }
}

/// Skia's `tanf`.
pub(crate) trait BrowserMath32 {
    fn browser_tan(self) -> f32;
}

impl BrowserMath32 for f32 {
    fn browser_tan(self) -> f32 {
        crate::libm32::tanf(self)
    }
}
