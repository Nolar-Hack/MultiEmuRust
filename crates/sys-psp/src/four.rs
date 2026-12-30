//! Quatre nombres calculés d'un coup : une couleur, ou quatre points voisins.

use std::ops::{Add, Div, Mul, Sub};

#[cfg(target_arch = "aarch64")]
mod chip {
    use std::arch::aarch64::*;
    pub type F = float32x4_t;
    // Ces instructions font partie de tout processeur de cette famille.
    macro_rules! two { ($($n:ident $i:ident)*) => { $(#[inline(always)] pub fn $n(a: F, b: F) -> F { unsafe { $i(a, b) } })* } }
    two!(add vaddq_f32 sub vsubq_f32 mul vmulq_f32 div vdivq_f32 min vminq_f32 max vmaxq_f32);
    #[inline(always)]
    pub fn load(v: [f32; 4]) -> F { unsafe { vld1q_f32(v.as_ptr()) } }
    #[inline(always)]
    pub fn splat(v: f32) -> F { unsafe { vdupq_n_f32(v) } }
    #[inline(always)]
    pub fn ints(v: F) -> [i32; 4] { unsafe { let mut o = [0; 4]; vst1q_s32(o.as_mut_ptr(), vcvtq_s32_f32(v)); o } }
    #[inline(always)]
    pub fn floor(v: F) -> F { unsafe { vrndmq_f32(v) } }
    #[inline(always)]
    pub fn floats(v: F) -> [f32; 4] { unsafe { let mut o = [0.0; 4]; vst1q_f32(o.as_mut_ptr(), v); o } }
    #[inline(always)]
    pub fn unpack(c: u32) -> F { unsafe { vcvtq_f32_u32(vmovl_u16(vget_low_u16(vmovl_u8(vcreate_u8(c as u64))))) } }
    #[inline(always)]
    pub fn pack(v: F) -> u32 { unsafe { let h = vmovn_u32(vcvtq_u32_f32(v)); vget_lane_u32::<0>(vreinterpret_u32_u8(vmovn_u16(vcombine_u16(h, h)))) } }
    #[inline(always)]
    pub fn blend(p: u64, q: u64, fx: u32, fy: u32) -> F {
        unsafe {
            let (p, q) = (vmovl_u8(vcreate_u8(p)), vmovl_u8(vcreate_u8(q)));
            let (x, y) = (fx as u16, fy as u16);
            let row = |r| vmla_n_u16(vmul_n_u16(vget_low_u16(r), 256 - x), vget_high_u16(r), x);
            vcvtq_f32_u32(vshrq_n_u32::<16>(vmlal_n_u16(vmull_n_u16(row(p), 256 - y), row(q), y)))
        }
    }
}

#[cfg(target_arch = "x86_64")]
mod chip {
    use std::arch::x86_64::*;
    pub type F = __m128;
    // Ces instructions font partie de tout processeur de cette famille.
    macro_rules! two { ($($n:ident $i:ident)*) => { $(#[inline(always)] pub fn $n(a: F, b: F) -> F { unsafe { $i(a, b) } })* } }
    two!(add _mm_add_ps sub _mm_sub_ps mul _mm_mul_ps div _mm_div_ps min _mm_min_ps max _mm_max_ps);
    #[inline(always)]
    pub fn load(v: [f32; 4]) -> F { unsafe { _mm_loadu_ps(v.as_ptr()) } }
    #[inline(always)]
    pub fn splat(v: f32) -> F { unsafe { _mm_set1_ps(v) } }
    #[inline(always)]
    pub fn ints(v: F) -> [i32; 4] { unsafe { let mut o = [0; 4]; _mm_storeu_si128(o.as_mut_ptr() as *mut __m128i, _mm_cvttps_epi32(v)); o } }
    #[inline(always)]
    pub fn floor(v: F) -> F { unsafe { let t = _mm_cvtepi32_ps(_mm_cvttps_epi32(v)); _mm_sub_ps(t, _mm_and_ps(_mm_cmplt_ps(v, t), _mm_set1_ps(1.0))) } }
    #[inline(always)]
    pub fn floats(v: F) -> [f32; 4] { unsafe { let mut o = [0.0; 4]; _mm_storeu_ps(o.as_mut_ptr(), v); o } }
    #[inline(always)]
    pub fn unpack(c: u32) -> F { unsafe { let z = _mm_setzero_si128(); _mm_cvtepi32_ps(_mm_unpacklo_epi16(_mm_unpacklo_epi8(_mm_cvtsi32_si128(c as i32), z), z)) } }
    #[inline(always)]
    pub fn pack(v: F) -> u32 { unsafe { let i = _mm_cvttps_epi32(v); let h = _mm_packs_epi32(i, i); _mm_cvtsi128_si32(_mm_packus_epi16(h, h)) as u32 } }
    #[inline(always)]
    pub fn blend(p: u64, q: u64, fx: u32, fy: u32) -> F {
        unsafe {
            let z = _mm_setzero_si128();
            let row = |v: u64| { let w = _mm_unpacklo_epi8(_mm_cvtsi64_si128(v as i64), z); _mm_add_epi16(_mm_mullo_epi16(w, _mm_set1_epi16((256 - fx) as i16)), _mm_mullo_epi16(_mm_srli_si128::<8>(w), _mm_set1_epi16(fx as i16))) };
            let long = |r, k: u32| { let k = _mm_set1_epi16(k as i16); _mm_unpacklo_epi16(_mm_mullo_epi16(r, k), _mm_mulhi_epu16(r, k)) };
            _mm_cvtepi32_ps(_mm_srli_epi32::<16>(_mm_add_epi32(long(row(p), 256 - fy), long(row(q), fy))))
        }
    }
}

#[derive(Clone, Copy)]
pub struct F4(chip::F);
impl F4 {
    #[inline(always)]
    pub fn new(v: [f32; 4]) -> Self { Self(chip::load(v)) }
    #[inline(always)]
    pub fn all(v: f32) -> Self { Self(chip::splat(v)) }
    #[inline(always)]
    pub fn min(self, o: Self) -> Self { Self(chip::min(self.0, o.0)) }
    #[inline(always)]
    pub fn max(self, o: Self) -> Self { Self(chip::max(self.0, o.0)) }
    /// L'entier juste en dessous.
    #[inline(always)]
    pub fn floor(self) -> Self { Self(chip::floor(self.0)) }
    #[inline(always)]
    pub fn ints(self) -> [i32; 4] { chip::ints(self.0) }
    #[inline(always)]
    pub fn floats(self) -> [f32; 4] { chip::floats(self.0) }
    /// Une couleur, chaque part entre 0 et 255.
    #[inline(always)]
    pub fn color(c: u32) -> Self { Self(chip::unpack(c)) }
    #[inline(always)]
    pub fn to_color(self) -> u32 { chip::pack(self.0) }
    /// Mélange quatre couleurs voisines, données deux par deux ; `fx` et `fy` sur 256.
    #[inline(always)]
    pub fn blend(top: u64, low: u64, fx: u32, fy: u32) -> Self { Self(chip::blend(top, low, fx, fy)) }
}
macro_rules! op { ($($t:ident $f:ident)*) => { $(impl $t for F4 { type Output = F4; #[inline(always)] fn $f(self, o: F4) -> F4 { F4(chip::$f(self.0, o.0)) } })* } }
op!(Add add Sub sub Mul mul Div div);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_blend_like_one_by_one() {
        let c = [0x10FF_0380, 0xFFFF_FFFF, 0, 0x8040_20FE];
        for (fx, fy) in [(0, 0), (255, 255), (1, 200), (128, 0), (77, 131)] {
            let want: [f32; 4] = std::array::from_fn(|i| {
                let g = |k: usize| c[k] >> (i * 8) & 255;
                (((g(0) * (256 - fx) + g(1) * fx) * (256 - fy) + (g(2) * (256 - fx) + g(3) * fx) * fy) >> 16) as f32
            });
            assert_eq!(F4::blend(c[0] as u64 | (c[1] as u64) << 32, c[2] as u64 | (c[3] as u64) << 32, fx, fy).floats(), want);
        }
        assert_eq!((F4::color(c[3]).floats(), F4::color(c[0]).to_color()), ([254.0, 32.0, 64.0, 128.0], c[0]));
        assert_eq!(F4::new([1.9, -1.9, 0.0, 300.5]).ints(), [1, -1, 0, 300]);
        assert_eq!(F4::new([1.9, -1.9, -2.0, 300.5]).floor().floats(), [1.0, -2.0, -2.0, 300.0]);
    }
}
