-- Structural verification for the Frostbite-style tile-mesh FFT model.
-- Scope: the cost arithmetic used in the simulation report and the
-- confluence claim (disjoint local updates commute). It does NOT verify
-- floating-point FFT correctness; the realfft golden does that in Rust.

def N : Nat := 2048
def stages : Nat := 11
def butterfliesPerStage : Nat := N / 2
def butterflies : Nat := butterfliesPerStage * stages
def macs : Nat := butterflies * 4
def tiles : Nat := 16
def dsp : Nat := tiles * 4

-- Cost ledger: 11 radix-2 stages x 1024 butterflies = 11264.
example : butterfliesPerStage = 1024 := by native_decide
example : butterflies = 11264 := by native_decide
example : macs = 45056 := by native_decide
example : dsp = 64 := by native_decide

-- A local update changes exactly one coordinate: locality / linearity.
def upd (i : Nat) (v : Nat) (s : Nat → Nat) : Nat → Nat :=
  fun k => if k = i then v else s k

-- Locality: outside the touched coordinate the state is unchanged.
theorem upd_local (i : Nat) (v : Nat) (s : Nat → Nat) (k : Nat) (hk : k ≠ i) :
    upd i v s k = s k := by
  simp [upd, hk]

-- Two disjoint local updates commute, so any tile/work-stealing order
-- produces the same state (confluence).
theorem upd_comm (i j : Nat) (hi : i ≠ j) (v w : Nat) (s : Nat → Nat) :
    upd j w (upd i v s) = upd i v (upd j w s) := by
  funext k
  by_cases hki : k = i
  · subst hki
    simp [upd, hi]
  · by_cases hkj : k = j
    · subst hkj
      simp [upd, hki]
    · simp [upd, hki, hkj]
