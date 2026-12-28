// The entries of `by_hash::WHOLE_NVIDIA`: as `whole.rs`, read only on an NVIDIA host, so that others
// keep the forms they had.
&[
    // The fog's resolve (8 x 8 x 1), a sibling of 40bc5fd052acfdf4, without group memory or waits: made
    // wave-wide it does not go through and falls back to waves of 32 lanes, while pairs of lanes run
    // two console lanes a host thread, with the exact OR of the 64 lanes' cells.
    (0x89ed_0b98_1f99_573c, Rule::LanePairs),
    // The trails' light atlas, the sibling of the sprites' (2561af9577c47289): the bounds of a wave's
    // cluster behind forward skips and backward branches, with first-lane reads made by scalars.
    (0xc06a_a621_12ff_ba4c, Rule::WaveWideMade),
    // The optical depth of the water: three whole-wave sums behind a branch on a scalar, then the first
    // lane's store, which misses lanes 32 to 63 where each half is a wave of its own.
    (0xa929_1095_52ce_1e84, Rule::LanePairs),
]
