//! An interior's slot with no object, passed over by the scan that asks each for its bounds (build b99f876b).
//!
//! The scan at `+0x50E7220` calls a getter (`+0x50E7610`, `lea rax, [rcx+0x70]; ret`) with the slot's pointer and reads what it gives. With no
//! object in the slot that is a read of address 0x70. The call (`+0x50E7329`) gets bounds nothing lies in then, so the scan takes the slot for one
//! that is out of view. `CLANCY_EMPTY_INTERIOR_GUARD=0` leaves the title's code as it is.
//!
//! From Clancy (`apps/clancy/src/hooks.rs`, `bounds_of`, GPL-3.0-or-later).

const RETAIL_BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const SWITCH: &str = "CLANCY_EMPTY_INTERIOR_GUARD";
const CALL: usize = 0x50E_7329;
const CALL_BYTES: [u8; 5] = [0xE8, 0xE2, 0x02, 0x00, 0x00];
const GETTER: usize = 0x50E_7610;
const GETTER_BYTES: [u8; 5] = [0x48, 0x8D, 0x41, 0x70, 0xC3];
/// Where an object has its bounds.
const BOUNDS_AT: usize = 0x70;

/// Each minimum above its maximum; aligned as the scan reads them.
#[repr(C, align(16))]
struct Bounds([f32; 8]);
static NOTHING: Bounds = Bounds([1.0, 1.0, 1.0, 1.0, -1.0, -1.0, -1.0, -1.0]);
static SAID: std::sync::Once = std::sync::Once::new();

/// In place of the getter, for that one call.
extern "system" fn bounds_of(object: usize) -> usize {
    if object == 0 {
        SAID.call_once(|| tracing::info!("interiors: a slot with no object is passed over, where the game would have stopped ({SWITCH}=0 lets it)"));
        return &raw const NOTHING as usize;
    }
    object + BOUNDS_AT
}

/// Before the title runs, on its image at `base`.
pub(super) fn install(blake3_hex: &str, base: usize) {
    if blake3_hex != RETAIL_BUILD || !super::stays_on(SWITCH) {
        return;
    }
    // SAFETY: code of this exact image, mapped at `base`; read only.
    let getter = unsafe { std::slice::from_raw_parts((base + GETTER) as *const u8, GETTER_BYTES.len()) };
    if getter != GETTER_BYTES {
        tracing::warn!("interiors: the code at title+{GETTER:#x} is {getter:02x?}, not the code read; nothing placed");
        return;
    }
    // SAFETY: a direct call of this image (`call_site` compares its bytes) to the getter above, whose signature the hook has; no title code runs yet.
    if let Err(e) = unsafe { clancy_native_loader::call_site(base + CALL, &CALL_BYTES, bounds_of as *const () as usize) } {
        tracing::warn!("interiors: the call at title+{CALL:#x} not changed: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_call_goes_to_the_getter() {
        let to = i32::from_le_bytes(CALL_BYTES[1..].try_into().unwrap());
        assert_eq!((CALL + 5).wrapping_add_signed(to as isize), GETTER);
        assert_eq!(usize::from(GETTER_BYTES[3]), BOUNDS_AT);
    }

    #[test]
    fn an_object_gives_its_own_bounds_and_no_object_gives_some_that_hold_nothing() {
        assert_eq!(bounds_of(0x1000), 0x1070);
        let none = bounds_of(0);
        assert_eq!(none % 16, 0);
        // SAFETY: the eight numbers above.
        let b = unsafe { &*(none as *const [f32; 8]) };
        assert!((0..4).all(|i| b[i] > b[i + 4]));
    }
}
