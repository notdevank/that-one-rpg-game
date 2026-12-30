class_name TsHash
extends RefCounted
## Deterministic hashing and PRNG primitives (port of crates/terrain_smooth/src/hash.rs).
##
## GDScript notes
## ---------------
## * Rust `u64` maps to GDScript `int` (64-bit signed, two's-complement, wrapping
##   arithmetic). Every function here reproduces the exact 64-bit bit pattern; callers
##   that need the unsigned value can treat the returned int as a u64 bit pattern.
## * GDScript `>>` is **arithmetic** (sign-propagating) and rejects negative literal
##   operands at parse time, so every logical (unsigned) right shift in the Rust code is
##   written here as `(z >> k) & MASK_k`. The masks are hard-coded in the hot paths.
## * `hash01(seed, x, y)` = `(hash2 >> 40) as f32 * 2^-24` -> bits 40..63 / 2^24.

# ---- u64 constants (as signed 64-bit literals) -------------------------------------
const GAMMA := -7046029254386353131        # 0x9E37_79B9_7F4A_7C15
const HASH2_SALT := -6884282663029611473   # 0xA076_1D64_78BD_642F
const HASH2_XMUL := -7046029254386353131   # 0x9E37_79B9_7F4A_7C15
const HASH2_YMUL := -4417276706812531889   # 0xC2B2_AE3D_27D4_EB4F
const HASH3_ZMUL := 1609587929392839161    # 0x1656_67B1_9E37_79F9
const MIX_A := -4658895280553007687        # 0xBF58_476D_1CE4_E5B9
const MIX_B := -7723592293110705685        # 0x94D0_49BB_1331_11EB
const INV_2_24 := 1.0 / 16777216.0
const INV_2_23 := 1.0 / 8388608.0


## Logical (unsigned) right shift of the 64-bit pattern `z` by `k` (1..=63).
static func ushr(z: int, k: int) -> int:
	if k <= 0:
		return z
	if k >= 64:
		return 0
	return (z >> k) & ((1 << (64 - k)) - 1)


## SplitMix64's finalizer: a bijective 64-bit avalanche mixer.
static func mix64(z: int) -> int:
	z = (z ^ ((z >> 30) & 0x3FFFFFFFF)) * MIX_A
	z = (z ^ ((z >> 27) & 0x1FFFFFFFFF)) * MIX_B
	return z ^ ((z >> 31) & 0x1FFFFFFFF)


## Hash a seed with a 2D integer coordinate (negatives are two's-complement reinterpreted).
static func hash2(seed: int, x: int, y: int) -> int:
	var h: int = seed ^ HASH2_SALT
	h ^= x * HASH2_XMUL
	h = mix64(h)
	h ^= y * HASH2_YMUL
	return mix64(h)


## Hash a seed with a 3D integer coordinate.
static func hash3(seed: int, x: int, y: int, z: int) -> int:
	var h: int = hash2(seed, x, y)
	return mix64(h ^ (z * HASH3_ZMUL))


## Uniform float in `[0, 1)` from a 2D integer coordinate.
static func hash01(seed: int, x: int, y: int) -> float:
	return float((hash2(seed, x, y) >> 40) & 0xFFFFFF) * INV_2_24


## Uniform float in `[0, 1)` from a 3D integer coordinate.
static func hash01_3(seed: int, x: int, y: int, z: int) -> float:
	return float((hash3(seed, x, y, z) >> 40) & 0xFFFFFF) * INV_2_24


## Uniform float in `[0, 1)` with 24 bits of precision from a raw u64 bit pattern.
static func u64_to_unit_f32(h: int) -> float:
	return float((h >> 40) & 0xFFFFFF) * INV_2_24


## Uniform float in `[-1, 1)` from a raw u64 bit pattern (noise.rs `value1` mapping:
## `(h >> 40) * 2^-23 - 1`).
static func u64_to_signed_value(h: int) -> float:
	return float((h >> 40) & 0xFFFFFF) * INV_2_23 - 1.0


## Unsigned 64-bit `<` on two's-complement bit patterns.
static func ult(a: int, b: int) -> bool:
	if (a < 0) != (b < 0):
		return a >= 0
	return a < b


## Unsigned 64-bit modulo `a % n` on a two's-complement bit pattern (n > 0).
static func umod(a: int, n: int) -> int:
	if a >= 0:
		return a % n
	var lo: int = a & 0xFFFFFFFF
	var hi: int = (a >> 32) & 0xFFFFFFFF
	return ((hi % n) * (4294967296 % n) + (lo % n)) % n


## SplitMix64 PRNG: used to derive independent per-field seeds from the world seed.
class SplitMix64:
	extends RefCounted
	var state: int

	func _init(seed_value: int = 0) -> void:
		state = seed_value

	func next_u64() -> int:
		state = state + GAMMA
		return TsHash.mix64(state)

	## Uniform float in `[0, 1)` with 24 bits of precision.
	func next_f32() -> float:
		return TsHash.u64_to_unit_f32(next_u64())

	## Uniform integer in `[0, n)` without modulo bias (n > 0).
	func below(n: int) -> int:
		var rem: int = TsHash.umod(-1, n)
		var zone: int = -1 - rem   # u64::MAX - (u64::MAX % n), wrapped
		while true:
			var x: int = next_u64()
			if TsHash.ult(x, zone):
				return TsHash.umod(x, n)
		return 0

	func clone() -> SplitMix64:
		return SplitMix64.new(state)
