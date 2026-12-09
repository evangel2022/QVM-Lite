//! Complex amplitude arithmetic on `f64` pairs.
//!
//! QVM-Lite does not depend on an external complex-number crate: only a handful
//! of operations are needed, and keeping them here makes the numerical
//! contract (and its unit tests) explicit.

use std::fmt;
use std::ops::{Add, AddAssign, Div, DivAssign, Mul, MulAssign, Neg, Sub, SubAssign};

/// A complex number stored as `re + i·im` with `f64` components.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Amplitude {
    /// Real part.
    pub re: f64,
    /// Imaginary part.
    pub im: f64,
}

impl Amplitude {
    /// The zero amplitude.
    pub const ZERO: Self = Self { re: 0.0, im: 0.0 };
    /// The amplitude `1`.
    pub const ONE: Self = Self { re: 1.0, im: 0.0 };
    /// The imaginary unit `i`.
    pub const I: Self = Self { re: 0.0, im: 1.0 };

    /// Construct from parts.
    #[must_use]
    pub const fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    /// A real amplitude.
    #[must_use]
    pub const fn real(v: f64) -> Self {
        Self { re: v, im: 0.0 }
    }

    /// A purely imaginary amplitude.
    #[must_use]
    pub const fn imag(v: f64) -> Self {
        Self { re: 0.0, im: v }
    }

    /// The complex conjugate.
    #[must_use]
    pub const fn conj(self) -> Self {
        Self {
            re: self.re,
            im: -self.im,
        }
    }

    /// Squared modulus `|z|^2 = re² + im²`.
    #[must_use]
    pub fn norm_sqr(self) -> f64 {
        self.re.mul_add(self.re, self.im * self.im)
    }

    /// Modulus `|z|`.
    #[must_use]
    pub fn norm(self) -> f64 {
        self.norm_sqr().sqrt()
    }

    /// Phase angle in radians.
    #[must_use]
    pub fn arg(self) -> f64 {
        self.im.atan2(self.re)
    }

    /// `true` when the amplitude contains no NaN or infinity.
    #[must_use]
    pub fn is_finite(self) -> bool {
        self.re.is_finite() && self.im.is_finite()
    }

    /// Edge length of the unit square rotated by the gate phase `θ`.
    #[must_use]
    pub fn from_phase(theta: f64) -> Self {
        Self {
            re: theta.cos(),
            im: theta.sin(),
        }
    }

    /// Compute `self` normalised by `norm`, returning [`Self::ZERO`] for a zero
    /// norm.
    #[must_use]
    pub fn normalized(self, norm: f64) -> Self {
        if norm > 0.0 && norm.is_finite() {
            Self {
                re: self.re / norm,
                im: self.im / norm,
            }
        } else {
            Self::ZERO
        }
    }

    /// The pair `e^{-iθ/2} = cos(θ/2) - i sin(θ/2)` used by rotation gates.
    #[must_use]
    pub fn from_angle_half(theta: f64) -> (Self, Self) {
        let c = (theta / 2.0).cos();
        let s = (theta / 2.0).sin();
        (Self::new(c, -s), Self::new(c, s))
    }
}

impl Add for Amplitude {
    type Output = Self;
    fn add(self, rhs: Self) -> Self::Output {
        Self {
            re: self.re + rhs.re,
            im: self.im + rhs.im,
        }
    }
}

impl AddAssign for Amplitude {
    fn add_assign(&mut self, rhs: Self) {
        self.re += rhs.re;
        self.im += rhs.im;
    }
}

impl Sub for Amplitude {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self::Output {
        Self {
            re: self.re - rhs.re,
            im: self.im - rhs.im,
        }
    }
}

impl SubAssign for Amplitude {
    fn sub_assign(&mut self, rhs: Self) {
        self.re -= rhs.re;
        self.im -= rhs.im;
    }
}

impl Mul for Amplitude {
    type Output = Self;
    fn mul(self, rhs: Self) -> Self::Output {
        // (a + bi)(c + di) = (ac - bd) + (ad + bc)i.
        //
        // Plain multiplication is used rather than `mul_add`: for complex
        // products the two terms can cancel exactly (for example `i * i`),
        // and the fused form makes the rounding behaviour of those exact
        // cancellations harder to reason about.
        Self {
            re: self.re * rhs.re - self.im * rhs.im,
            im: self.re * rhs.im + self.im * rhs.re,
        }
    }
}

impl MulAssign for Amplitude {
    fn mul_assign(&mut self, rhs: Self) {
        *self = *self * rhs;
    }
}

impl Div for Amplitude {
    type Output = Self;
    fn div(self, rhs: Self) -> Self::Output {
        let d = rhs.norm_sqr();
        Self {
            re: self.re.mul_add(rhs.re, self.im * rhs.im) / d,
            im: self.im.mul_add(rhs.re, -(self.re * rhs.im)) / d,
        }
    }
}

impl DivAssign for Amplitude {
    fn div_assign(&mut self, rhs: Self) {
        *self = *self / rhs;
    }
}

impl Neg for Amplitude {
    type Output = Self;
    fn neg(self) -> Self::Output {
        Self {
            re: -self.re,
            im: -self.im,
        }
    }
}

impl Mul<f64> for Amplitude {
    type Output = Self;
    fn mul(self, rhs: f64) -> Self::Output {
        Self {
            re: self.re * rhs,
            im: self.im * rhs,
        }
    }
}

impl fmt::Display for Amplitude {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.im == 0.0 {
            write!(f, "{:.6}", self.re)
        } else if self.re == 0.0 {
            write!(f, "{:.6}i", self.im)
        } else if self.im < 0.0 {
            write!(f, "{:.6}-{:.6}i", self.re, -self.im)
        } else {
            write!(f, "{:.6}+{:.6}i", self.re, self.im)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Amplitude, b: Amplitude, eps: f64) -> bool {
        (a.re - b.re).abs() < eps && (a.im - b.im).abs() < eps
    }

    #[test]
    fn arithmetic() {
        let a = Amplitude::new(1.0, 2.0);
        let b = Amplitude::new(3.0, -1.0);
        assert_eq!(a + b, Amplitude::new(4.0, 1.0));
        assert_eq!(a - b, Amplitude::new(-2.0, 3.0));
        assert_eq!(a * b, Amplitude::new(5.0, 5.0));
        assert!(close(a / b, Amplitude::new(0.1, 0.7), 1e-15));
        assert_eq!(Amplitude::I * Amplitude::I, -Amplitude::ONE);
    }

    #[test]
    fn norms_and_conjugates() {
        let a = Amplitude::new(3.0, 4.0);
        assert_eq!(a.norm_sqr(), 25.0);
        assert_eq!(a.norm(), 5.0);
        assert_eq!(a.conj(), Amplitude::new(3.0, -4.0));
        assert!((a * a.conj() - Amplitude::real(25.0)).norm() < 1e-12);
    }

    #[test]
    fn phases() {
        let e_it = Amplitude::from_phase(std::f64::consts::PI / 2.0);
        assert!(close(e_it, Amplitude::I, 1e-12));
        let e_it = Amplitude::from_phase(std::f64::consts::PI);
        assert!(close(e_it, -Amplitude::ONE, 1e-12));
        let (a, b) = Amplitude::from_angle_half(std::f64::consts::PI);
        assert!(close(a, Amplitude::imag(-1.0), 1e-12));
        assert!(close(b, Amplitude::imag(1.0), 1e-12));
    }

    #[test]
    fn normalisation_guard() {
        assert_eq!(Amplitude::real(1.0).normalized(0.0), Amplitude::ZERO);
        assert_eq!(Amplitude::real(1.0).normalized(f64::NAN), Amplitude::ZERO);
        assert_eq!(Amplitude::real(2.0).normalized(2.0), Amplitude::ONE);
    }

    #[test]
    fn finiteness() {
        assert!(Amplitude::ONE.is_finite());
        assert!(!Amplitude::new(f64::NAN, 0.0).is_finite());
        assert!(!Amplitude::new(0.0, f64::INFINITY).is_finite());
    }
}
