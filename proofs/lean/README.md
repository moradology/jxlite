# Lean checks for jxlite

With [elan](https://github.com/leanprover/elan) on PATH, run from the repository root:

```sh
cd proofs/lean
lake build
lake env lean check_axioms.lean
```

The toolchain file selects Lean 4.36.0. There are no package dependencies.
The audit checks every declaration in [Modular.lean](JxliteProofs/Modular.lean),
including generated helpers, and reports the named theorem count. Only
`propext`, `Classical.choice` and `Quot.sound` are allowed as dependencies.

The models are handwritten. Lean checks their arithmetic, not the Rust source
or the complete JPEG XL stream.

- **YCoCg-R** uses floor division for signed shifts. The inverse works over all
  integers. The forward intermediate bounds cover unsigned 8- and 16-bit RGB.
- **HybridUint** uses unbounded natural numbers and valid field widths.
  Decoding recovers the width from the token. This does not check the choice
  of Rust configurations or their token limits.
- **rANS** assumes positive symbol frequencies and valid cumulative intervals
  in a 4096-slot table. The alias version assumes the two lookup tables undo
  each other. Histogram normalization and table construction are outside scope.
  From a state in `[2^16, 2^32)`, the encoder emits one low word at or above
  `freq * 2^20`. Encoding restores the state range for any 12-bit index.
- **Bit writer** models flushing whole bytes by division and remainder.
  Starting below 64 pending bits makes the shift counts legal. The stronger
  bound of fewer than eight pending bits at call boundaries ensures that the
  accumulator needs at most 39 bits. A zero-width write returns immediately.
