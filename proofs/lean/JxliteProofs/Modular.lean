import Std

namespace JxliteProofs.Modular

/-! YCoCg-R. Division on Int by positive 2 rounds down, including for odd
negative differences, just like the signed right shifts in transforms.rs. -/

def forward_ycocgr_pixel (r g b : Int) : Int × Int × Int :=
  let co := r - b
  let tmp := b + co / 2
  let cg := g - tmp
  let y := tmp + cg / 2
  (y, co, cg)

def inverse_ycocgr_pixel (pixel : Int × Int × Int) : Int × Int × Int :=
  let (y, co, cg) := pixel
  let tmp := y - cg / 2
  let g := cg + tmp
  let b := tmp - co / 2
  (co + b, g, b)

theorem ycocgr_roundtrip (r g b : Int) :
    inverse_ycocgr_pixel (forward_ycocgr_pixel r g b) = (r, g, b) := by
  simp only [inverse_ycocgr_pixel, forward_ycocgr_pixel, Prod.mk.injEq]
  omega

def inside_i32 (x : Int) : Prop := -2147483648 ≤ x ∧ x ≤ 2147483647

def intermediates_safe (r g b : Int) : Prop :=
  let (y, co, cg) := forward_ycocgr_pixel r g b
  inside_i32 co ∧ inside_i32 (co / 2) ∧ inside_i32 (b + co / 2) ∧
    inside_i32 cg ∧ inside_i32 (cg / 2) ∧ inside_i32 y

theorem ycocgr_u16 (r g b : Int) (hr : 0 ≤ r ∧ r ≤ 65535)
    (hg : 0 ≤ g ∧ g ≤ 65535) (hb : 0 ≤ b ∧ b ≤ 65535) :
    intermediates_safe r g b := by
  simp only [intermediates_safe, forward_ycocgr_pixel, inside_i32]
  omega

theorem ycocgr_u8 (r g b : Int) (hr : 0 ≤ r ∧ r ≤ 255)
    (hg : 0 ≤ g ∧ g ≤ 255) (hb : 0 ≤ b ∧ b ≤ 255) :
    intermediates_safe r g b :=
  ycocgr_u16 r g b (by omega) (by omega) (by omega)

/-! HybridUint. A field of width w has radix 2^w. Division shifts right,
remainder masks, and d*q+r appends a field r < d to q. -/

private theorem unpack {d r : Nat} (q : Nat) (hr : r < d) :
    (d * q + r) / d = q ∧ (d * q + r) % d = r := by
  have hd : 0 < d := by omega
  rw [Nat.add_comm (d * q), Nat.add_mul_div_left r q hd,
    Nat.add_mul_mod_self_left, Nat.div_eq_of_lt hr, Nat.mod_eq_of_lt hr, Nat.zero_add]
  exact ⟨rfl, rfl⟩

structure IntegerConfig where
  split_exponent : Nat
  msb_in_token : Nat
  lsb_in_token : Nat
  valid : msb_in_token + lsb_in_token ≤ split_exponent

def IntegerConfig.split (c : IntegerConfig) : Nat := 2 ^ c.split_exponent

-- The result is (token, extra_bits, nb_extra_bits).
def encode_hybrid_uint (c : IntegerConfig) (v : Nat) : Nat × Nat × Nat :=
  if v < c.split then (v, 0, 0) else
    let e := v.log2
    let n := e - (c.msb_in_token + c.lsb_in_token)
    let L := 2 ^ c.lsb_in_token
    let M := 2 ^ c.msb_in_token
    let high := v / L / (2 ^ n) % M
    let token := c.split + (L * (M * (e - c.split_exponent) + high) + v % L)
    (token, v / L % (2 ^ n), n)

-- Recover the width from the token alone. The leading 1 is implicit.
def decode_hybrid_uint (c : IntegerConfig) (code : Nat × Nat × Nat) : Nat :=
  let token := code.1
  if token < c.split then token else
    let L := 2 ^ c.lsb_in_token
    let M := 2 ^ c.msb_in_token
    let packed := token - c.split
    let e := c.split_exponent + packed / L / M
    let n := e - (c.msb_in_token + c.lsb_in_token)
    L * (2 ^ n * (M + packed / L % M) + code.2.1) + packed % L

theorem hybrid_extra_fits (c : IntegerConfig) (v : Nat) :
    let code := encode_hybrid_uint c v
    code.2.1 < 2 ^ code.2.2 := by
  by_cases h : v < c.split
  · rw [encode_hybrid_uint, ite_eq_left h]
    exact Nat.two_pow_pos 0
  · rw [encode_hybrid_uint, ite_eq_right h]
    exact Nat.mod_lt _ (Nat.two_pow_pos _)

private theorem leading_one (v l n m : Nat) (hv : v ≠ 0)
    (he : l + n + m = v.log2) :
    v / (2 ^ l) / (2 ^ n) / (2 ^ m) = 1 := by
  rw [Nat.div_div_eq_div_mul v (2 ^ l) (2 ^ n), Nat.div_div_eq_div_mul,
    ← Nat.pow_add, ← Nat.pow_add, he]
  apply Nat.div_eq_of_lt_le
  · rw [Nat.one_mul]
    exact Nat.log2_self_le hv
  · rw [Nat.mul_comm (1 + 1), ← Nat.pow_succ]
    exact Nat.lt_log2_self

theorem hybrid_roundtrip (c : IntegerConfig) (v : Nat) :
    decode_hybrid_uint c (encode_hybrid_uint c v) = v := by
  by_cases h : v < c.split
  · simp [encode_hybrid_uint, decode_hybrid_uint, h]
  have hs : c.split_exponent ≤ v.log2 := by
    have hu : v < 2 ^ (v.log2 + 1) := Nat.lt_log2_self
    have hp : 2 ^ c.split_exponent < 2 ^ (v.log2 + 1) :=
      Nat.lt_of_le_of_lt (Nat.le_of_not_lt h) hu
    have := (Nat.pow_lt_pow_iff_right (by decide : 1 < 2)).mp hp
    omega
  have hv : v ≠ 0 := by
    have hp : 0 < c.split := Nat.two_pow_pos _
    omega
  let L := 2 ^ c.lsb_in_token
  let M := 2 ^ c.msb_in_token
  let n := v.log2 - (c.msb_in_token + c.lsb_in_token)
  let N := 2 ^ n
  let x := v / L / N
  let upper := M * (v.log2 - c.split_exponent) + x % M
  let packed := L * upper + v % L
  have hx : x / M = 1 :=
    leading_one v c.lsb_in_token n c.msb_in_token hv (by
      have := c.valid
      dsimp [n]
      omega)
  have htop : M + x % M = x := by
    have ht := Nat.div_add_mod x M
    rw [hx, Nat.mul_one] at ht
    exact ht
  have hl : v % L < L := Nat.mod_lt _ (Nat.two_pow_pos _)
  have hm : x % M < M := Nat.mod_lt _ (Nat.two_pow_pos _)
  have htoken : encode_hybrid_uint c v = (c.split + packed, v / L % N, n) := by
    rw [encode_hybrid_uint, ite_eq_right h]
  have low_fields : packed / L = upper ∧ packed % L = v % L := unpack upper hl
  have high_fields : upper / M = v.log2 - c.split_exponent ∧ upper % M = x % M :=
    unpack (v.log2 - c.split_exponent) hm
  rw [htoken]
  simp only [decode_hybrid_uint, ite_eq_right (show ¬ c.split + packed < c.split by omega),
    Nat.add_sub_cancel_left]
  rw [low_fields.1, low_fields.2, high_fields.1, high_fields.2, Nat.add_sub_of_le hs, htop]
  change L * (N * (v / L / N) + v / L % N) + v % L = v
  rw [Nat.div_add_mod, Nat.div_add_mod]

-- Mirrors SAFE_INT_CONFIGS in src/entropy.rs. Each constructor checks the widths.
def safeIntConfigs : List IntegerConfig :=
  [⟨0, 0, 0, by decide⟩,
   ⟨2, 0, 0, by decide⟩,
   ⟨3, 1, 0, by decide⟩,
   ⟨4, 1, 0, by decide⟩,
   ⟨4, 2, 0, by decide⟩,
   ⟨4, 1, 1, by decide⟩,
   ⟨5, 1, 0, by decide⟩,
   ⟨5, 1, 1, by decide⟩,
   ⟨5, 2, 0, by decide⟩,
   ⟨6, 1, 0, by decide⟩,
   ⟨6, 1, 1, by decide⟩,
   ⟨6, 2, 0, by decide⟩,
   ⟨7, 0, 0, by decide⟩,
   ⟨7, 1, 0, by decide⟩]

-- Appending a digit below radix d to a prefix below limit.
private theorem append_lt {d x r limit : Nat} (hx : x < limit) (hr : r < d) :
    d * x + r < d * limit := by
  have h := Nat.mul_le_mul_left d (Nat.succ_le_of_lt hx)
  rw [Nat.mul_succ] at h
  omega

-- A u32 has exponent at most 31. Bound each packed field separately,
-- then check the exclusive upper bound against LZ77_MIN_SYMBOL.
theorem hybrid_whitelist_safe (c : IntegerConfig) (hc : c ∈ safeIntConfigs)
    (v : Nat) (hv : v < 2 ^ 32) :
    c.msb_in_token + c.lsb_in_token ≤ c.split_exponent ∧
    (encode_hybrid_uint c v).1 < 224 := by
  have limits : ∀ a ∈ safeIntConfigs,
      a.split + 2 ^ a.lsb_in_token * (2 ^ a.msb_in_token * (31 - a.split_exponent + 1)) ≤ 224 :=
    by decide
  have bound := limits c hc
  refine ⟨c.valid, ?_⟩
  unfold encode_hybrid_uint
  split
  · change v < 224
    omega
  · have he : v.log2 ≤ 31 := by
      by_cases hz : v = 0
      · subst v
        decide
      · have hp := Nat.lt_of_le_of_lt (Nat.log2_self_le hz) hv
        have := (Nat.pow_lt_pow_iff_right (by decide : 1 < 2)).mp hp
        omega
    refine Nat.lt_of_lt_of_le ?_ bound
    refine Nat.add_lt_add_left ?_ c.split
    refine append_lt ?_ (Nat.mod_lt _ (Nat.two_pow_pos _))
    refine append_lt ?_ (Nat.mod_lt _ (Nat.two_pow_pos _))
    omega

/-! rANS. The logical slot is contiguous. Rust's inv_alias maps that slot
to a physical 12-bit index before it is appended to the quotient. -/

def ANS_TAB_SIZE : Nat := 4096

theorem table_size : ANS_TAB_SIZE = 2 ^ 12 := by decide

def ans_encode (freq cum s : Nat) : Nat :=
  s / freq * ANS_TAB_SIZE + (cum + s % freq)

def ans_decode (freq cum encoded : Nat) : Nat :=
  encoded / ANS_TAB_SIZE * freq + (encoded % ANS_TAB_SIZE - cum)

theorem ans_roundtrip (freq cum s : Nat) (hf : 0 < freq)
    (hc : cum + freq ≤ ANS_TAB_SIZE) :
    let t := ans_encode freq cum s
    cum ≤ t % ANS_TAB_SIZE ∧ t % ANS_TAB_SIZE < cum + freq ∧
      ans_decode freq cum t = s := by
  have hr := Nat.mod_lt s hf
  have hi : cum + s % freq < ANS_TAB_SIZE := by omega
  obtain ⟨hq, hm⟩ := unpack (s / freq) hi
  simp only [ans_decode, ans_encode]
  rw [Nat.mul_comm (s / freq) ANS_TAB_SIZE,
    hq, hm, Nat.add_sub_cancel_left, Nat.mul_comm (s / freq) freq, Nat.div_add_mod]
  omega

def ans_alias_encode (invAlias : Nat → Nat) (freq cum s : Nat) : Nat :=
  s / freq * ANS_TAB_SIZE + invAlias (cum + s % freq)

theorem ans_alias_roundtrip (invAlias slotOf : Nat → Nat)
    (hmap : ∀ i, i < ANS_TAB_SIZE → invAlias i < ANS_TAB_SIZE ∧ slotOf (invAlias i) = i)
    (freq cum s : Nat) (hf : 0 < freq) (hc : cum + freq ≤ ANS_TAB_SIZE) :
    let t := ans_alias_encode invAlias freq cum s
    t / ANS_TAB_SIZE * freq + (slotOf (t % ANS_TAB_SIZE) - cum) = s := by
  have hr := Nat.mod_lt s hf
  obtain ⟨hi, ha⟩ := hmap (cum + s % freq) (by omega)
  obtain ⟨hq, hm⟩ := unpack (s / freq) hi
  simp only [ans_alias_encode]
  rw [Nat.mul_comm (s / freq) ANS_TAB_SIZE, hq, hm, ha,
    Nat.add_sub_cancel_left, Nat.mul_comm (s / freq) freq, Nat.div_add_mod]

def renorm (freq s : Nat) : Nat :=
  if s ≥ freq * 1048576 then s / 65536 else s

theorem ans_signature : 2 ^ 16 ≤ (0x00130000 : Nat) ∧ (0x00130000 : Nat) < 2 ^ 32 :=
  by decide

-- The comparison is widened to u64. One word suffices, and the decoder
-- can detect exactly when it needs that word from the reduced state.
theorem renorm_bounds (freq s : Nat) (hf : 0 < freq) (hf' : freq ≤ ANS_TAB_SIZE)
    (hs : 65536 ≤ s) (hs' : s < 4294967296) :
    freq * 1048576 < 2 ^ 64 ∧
    freq * 16 ≤ renorm freq s ∧ renorm freq s < freq * 1048576 ∧
    (renorm freq s < 65536 ↔ s ≥ freq * 1048576) ∧
    (s ≥ freq * 1048576 →
      s % 65536 < 65536 ∧ renorm freq s * 65536 + s % 65536 = s) := by
  unfold ANS_TAB_SIZE at hf'
  unfold renorm
  split <;> omega

-- Covers either slot arrangement, for every physical index in the table.
theorem ans_state_bounds (freq s idx : Nat) (hf : 0 < freq) (hf' : freq ≤ ANS_TAB_SIZE)
    (hs : 65536 ≤ s) (hs' : s < 4294967296) (hi : idx < ANS_TAB_SIZE) :
    let q := renorm freq s / freq
    q < 2 ^ 20 ∧ 2 ^ 16 ≤ q * ANS_TAB_SIZE + idx ∧ q * ANS_TAB_SIZE + idx < 2 ^ 32 := by
  obtain ⟨_, hlo, hhi, _⟩ := renorm_bounds freq s hf hf' hs hs'
  rw [Nat.mul_comm] at hlo hhi
  have hq := (Nat.le_div_iff_mul_le hf).mpr hlo
  have hq' := (Nat.div_lt_iff_lt_mul hf).mpr hhi
  unfold ANS_TAB_SIZE at hi ⊢
  omega

-- Decode first, then read the emitted low word exactly when the
-- decoded state falls below the normalization interval.
def refill (decoded w : Nat) : Nat :=
  if decoded < 65536 then decoded * 65536 + w else decoded

theorem ans_alias_renorm_encode_roundtrip (invAlias slotOf : Nat → Nat)
    (hmap : ∀ i, i < ANS_TAB_SIZE → invAlias i < ANS_TAB_SIZE ∧ slotOf (invAlias i) = i)
    (freq cum s : Nat) (hf : 0 < freq) (hc : cum + freq ≤ ANS_TAB_SIZE)
    (hs : 2 ^ 16 ≤ s) (hs' : s < 2 ^ 32) :
    let w := s % 65536
    let t := ans_alias_encode invAlias freq cum (renorm freq s)
    let decoded := t / ANS_TAB_SIZE * freq + (slotOf (t % ANS_TAB_SIZE) - cum)
    2 ^ 16 ≤ t ∧ t < 2 ^ 32 ∧ refill decoded w = s := by
  have hf' : freq ≤ ANS_TAB_SIZE := by omega
  have hr := Nat.mod_lt (renorm freq s) hf
  have hi := (hmap (cum + renorm freq s % freq) (by omega)).1
  obtain ⟨_, hlo, hhi⟩ := ans_state_bounds freq s _ hf hf' hs hs' hi
  refine ⟨hlo, hhi, ?_⟩
  have hdecode := ans_alias_roundtrip invAlias slotOf hmap freq cum (renorm freq s) hf hc
  obtain ⟨_, _, _, hread, hword⟩ := renorm_bounds freq s hf hf' hs hs'
  refine Eq.trans (congrArg (fun d => refill d (s % 65536)) hdecode) ?_
  change refill (renorm freq s) (s % 65536) = s
  unfold refill
  split
  · rename_i h
    exact (hword (hread.mp h)).2
  · rename_i h
    unfold renorm
    rw [ite_eq_right (mt hread.mpr h)]

-- Contiguous slots are the identity alias permutation.
theorem ans_renorm_encode_roundtrip (freq cum s : Nat) (hf : 0 < freq)
    (hc : cum + freq ≤ ANS_TAB_SIZE) (hs : 2 ^ 16 ≤ s) (hs' : s < 2 ^ 32) :
    let w := s % 65536
    let t := ans_encode freq cum (renorm freq s)
    2 ^ 16 ≤ t ∧ t < 2 ^ 32 ∧ refill (ans_decode freq cum t) w = s := by
  exact ans_alias_renorm_encode_roundtrip id id (fun _ hi => ⟨hi, rfl⟩) freq cum s hf hc hs hs'

/-! LsbBitWriter. Each loop iteration consumes eight bits. The quotient
counts the flushed bytes, and the remainder counts the pending bits. -/

def pending (bits n : Nat) : Nat :=
  if n = 0 then bits else (bits + n) % 8

theorem writer_shifts (bits n : Nat) (hb : bits < 64) (hn : n ≤ 32) :
    pending bits n < 64 ∧ bits + n < 2 ^ 32 ∧
    (n ≠ 0 → bits < 64 ∧ (n ≠ 32 → n < 64) ∧ 8 < 64 ∧
      bits + n = 8 * ((bits + n) / 8) + pending bits n) := by
  unfold pending
  split <;> omega

def masked (v n : Nat) : Nat := if n = 32 then v else v % (2 ^ n)

-- The constructor starts at zero. Under the inductive bound bits < 8,
-- the pending low bits and the shifted payload occupy disjoint fields.
theorem writer_capacity (acc bits v n : Nat) (hb : bits < 8) (hn : n ≤ 32)
    (ha : acc < 2 ^ bits) (hv : v < 2 ^ 32) :
    pending bits n < 8 ∧ bits + n ≤ 39 ∧
    2 ^ bits * masked v n + acc < 2 ^ (bits + n) ∧
    2 ^ (bits + n) ≤ 2 ^ 64 := by
  have hm : masked v n < 2 ^ n := by
    unfold masked
    split
    · subst n
      exact hv
    · exact Nat.mod_lt _ (Nat.two_pow_pos _)
  refine ⟨?_, by omega, ?_, Nat.pow_le_pow_right (by decide) (by omega)⟩
  · unfold pending
    split <;> omega
  · have h := Nat.mul_le_mul_left (2 ^ bits) (Nat.succ_le_of_lt hm)
    rw [Nat.mul_succ] at h
    rw [Nat.pow_add]
    omega

-- Repeated right shifts by eight leave an accumulator that fits the
-- pending count, so the next call can reuse the capacity bound.
theorem writer_flush (a bits n : Nat) (hb : bits < 8) (ha : a < 2 ^ (bits + n)) :
    a / 2 ^ (8 * ((bits + n) / 8)) < 2 ^ pending bits n := by
  apply (Nat.div_lt_iff_lt_mul (Nat.two_pow_pos _)).mpr
  have hc : pending bits n + 8 * ((bits + n) / 8) = bits + n := by
    unfold pending
    split <;> omega
  rw [← Nat.pow_add, hc]
  exact ha

end JxliteProofs.Modular
