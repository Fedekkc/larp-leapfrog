//! `v_dot4_i32_i8` (VOP3P) and `v_dot4c_i32_i8` (VOP2) for the DXIL emitter:
//! an accumulator plus the four products of the signed bytes of two dwords,
//! wrapping at 32 bits.
//!
//! Each byte is sign-extended and turned into a float, and the products are
//! summed with float multiply-adds. Every step is exact: a product of two
//! signed bytes is at most 2^14 in magnitude and the sum of four at most
//! 2^16, well inside a float's 24-bit significand. Only the final sum goes
//! back to an integer, for the wrapping add of the accumulator. Host
//! drivers' own packed dot product intrinsics are not used: at least one
//! gives wrong sums when the weights are constants (it loses the sign of
//! their bytes).

use super::{Bin, Cast, Inst, Lower, Operand, Reg, V, Why};
use crate::gfx10::Fields;

impl Lower<'_> {
    /// The result of `v_dot4_i32_i8` or `v_dot4c_i32_i8` `inst`: the signed
    /// byte products of src0 and src1 added to src2 (VOP3P) or to the
    /// destination's old value (the VOP2 accumulating form).
    pub(super) fn dot4_i8(&mut self, inst: &Inst) -> Result<V, Why> {
        let Fields::Valu(v) = &inst.fields else {
            unreachable!()
        };
        if v.clamp || v.neg != 0 || v.neg_hi != 0 {
            return Err("modifiers on an integer dot product");
        }
        let c = self.cur;
        let (a, b, acc) = if inst.name() == "v_dot4_i32_i8" {
            // Each 16-bit half of src0 and src1 is the one op_sel (low) and
            // op_sel_hi (high) pick, as for the other packed instructions.
            let mut whole = [None; 2];
            for (k, w) in whole.iter_mut().enumerate() {
                let lo = self.packed_src(inst, k, false, false)?;
                let hi = self.packed_src(inst, k, true, false)?;
                let k16 = self.s.m.i32(16);
                let hi = self.s.m.bin(c, Bin::Shl, hi, k16);
                *w = Some(self.s.m.bin(c, Bin::Or, lo, hi));
            }
            let [Some(a), Some(b)] = whole else {
                unreachable!()
            };
            (a, b, self.src(inst, 2)?)
        } else {
            let Some(Operand::Vector { reg, .. }) = v.dst else {
                return Err("an accumulator");
            };
            let old = inst.read(Reg::V(reg)).ok_or("an accumulator")?;
            let acc = self.i32_of(old)?;
            (self.src(inst, 0)?, self.src(inst, 1)?, acc)
        };
        let f32t = self.s.t.f32;
        let k24 = self.s.m.i32(24);
        let mut sum: Option<V> = None;
        for i in 0..4u32 {
            // Byte i, sign-extended: moved to the top, then shifted down arithmetically.
            let byte = |l: &mut Self, x: V| {
                let up = l.s.m.i32(24 - 8 * i);
                let t = l.s.m.bin(c, Bin::Shl, x, up);
                let t = l.s.m.bin(c, Bin::AShr, t, k24);
                l.s.m.cast(c, Cast::SiToFp, t, f32t)
            };
            let (x, y) = (byte(self, a), byte(self, b));
            sum = Some(match sum {
                None => self.s.m.bin(c, Bin::Mul, x, y),
                Some(s) => self.fmad(x, y, s),
            });
        }
        let sum = sum.expect("four products");
        let sum = self.s.m.cast(c, Cast::FpToSi, sum, self.s.t.i32);
        Ok(self.s.m.bin(c, Bin::Add, acc, sum))
    }
}
