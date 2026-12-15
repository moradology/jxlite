# Lean checks for jxlite

With [elan](https://github.com/leanprover/elan) on PATH, run from the repository root:

```sh
cd proofs/lean
lake build
lake env lean check_axioms.lean
```

The toolchain file selects Lean 4.36.0. There are no package dependencies.
The audit checks every declaration in [Modular.lean](JxliteProofs/Modular.lean),
including generated helpers, and requires exactly 20 named theorems. Only
`propext`, `Classical.choice` and `Quot.sound` are allowed as dependencies.

The models are handwritten without mechanical extraction from Rust.
The proofs cover their arithmetic and exclude full JPEG XL streams.

- **YCoCg-R** uses floor division for signed shifts. The inverse works over all
  integers. The forward intermediate bounds cover unsigned 8- and 16-bit RGB.
- **HybridUint** uses unbounded natural numbers and valid field widths.
  Decoding recovers the width from the token. The model mirrors all
  14 entries of `SAFE_INT_CONFIGS` in `src/entropy.rs`. Each entry satisfies
  `msb + lsb ≤ split_exponent`, and every `u32` produces a token below
  `LZ77_MIN_SYMBOL` (224). Width validity alone would admit `(7, 2, 0)`,
  which reaches 227. Keep the handwritten list in sync with Rust.
- **rANS** assumes positive symbol frequencies and valid cumulative intervals
  in a 4096-slot table. The alias version assumes the two lookup tables undo
  each other. The histogram normalization loop
  and alias-table construction are outside scope.
  From a state in `[2^16, 2^32)`, the encoder emits one low word at or above
  `freq * 2^20`. Encoding restores the state range.
  The composed proof covers both branches. Decoding recovers the reduced
  state, and refilling exactly when it is below `2^16` restores the original
  state. Contiguous slots use the identity alias bijection.
- **Bit writer** models flushing whole bytes by division and remainder.
  Starting below 64 pending bits makes the shift counts legal. The stronger
  bound of fewer than eight pending bits at call boundaries ensures that the
  accumulator needs at most 39 bits. A zero-width write returns immediately.
