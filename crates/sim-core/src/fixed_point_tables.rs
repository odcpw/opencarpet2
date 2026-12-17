/// Truncated arctangent in 2,048-step turn units for ratios from 0/256 to 256/256.
pub const LEGACY_ATAN: [u16; 257] = atan_table();

/// Seed lookup for the integer square root, indexed by the highest set bit.
pub const LEGACY_SQRT_SEED: [u16; 224] = sqrt_seed_table();

const fn atan_table() -> [u16; 257] {
    use std::f64::consts::{FRAC_PI_4, TAU};

    let mut table = [0; 257];
    let mut index = 0;
    while index < 256 {
        let ratio = index as f64 / 256.0;
        // Reduce the Taylor series argument to [-1/3, 1/2].
        let radians = if ratio < 0.5 {
            atan_series(ratio)
        } else {
            FRAC_PI_4 + atan_series((ratio - 1.0) / (ratio + 1.0))
        };
        table[index] = (radians * (2048.0 / TAU)) as u16;
        index += 1;
    }
    table[256] = 256; // atan(1) is exactly one eighth of a turn.
    table
}

const fn atan_series(ratio: f64) -> f64 {
    let square = ratio * ratio;
    let mut term = ratio;
    let mut sum = term;
    let mut divisor = 3;
    while divisor <= 31 {
        term *= -square;
        sum += term / divisor as f64;
        divisor += 2;
    }
    sum
}

const fn sqrt_seed_table() -> [u16; 224] {
    let mut table = [0; 224];
    let mut bit = 0;
    while bit < 31 {
        table[bit] = (1_u64 << (bit + 1)).isqrt() as u16;
        bit += 1;
    }
    table[31] = u16::MAX; // The upper bound of 65,536 saturates a seed word.
    let mut index = 0;
    while index < SQRT_COMPATIBILITY_TAIL.len() {
        table[32 + index] = SQRT_COMPATIBILITY_TAIL[index];
        index += 1;
    }
    table
}

// A u32 has only 32 possible highest set bits. Preserve the remaining words
// for callers that consume the public 224-entry table.
const SQRT_COMPATIBILITY_TAIL: [u16; 192] = [
    35669, 20716, 21073, 47718, 968, 3942, 17846, 60936, 51634, 17802, 60940, 17802, 60944, 17802,
    60948, 22874, 51544, 21955, 60555, 21328, 21073, 22358, 32139, 35336, 3141, 25994, 49420, 4320,
    17802, 35340, 3173, 19851, 35600, 33753, 995, 59841, 33538, 249, 2932, 44019, 64387, 29696,
    35588, 62411, 24490, 23134, 23385, 51544, 21955, 60555, 21328, 21073, 22358, 30091, 35596,
    2173, 19851, 35600, 33753, 995, 59841, 33538, 249, 2932, 42483, 64387, 29696, 35588, 62411,
    24484, 23134, 23385, 51544, 21955, 60555, 20823, 35664, 2173, 46863, 3149, 51563, 35408, 4165,
    25994, 49424, 4320, 17802, 35344, 4197, 44019, 22872, 51551, 21955, 60555, 20823, 35664, 2173,
    46863, 3149, 51561, 160, 0, 17802, 35344, 4197, 57537, 35344, 4165, 25994, 62224, 22699, 24409,
    50121, 0, 35669, 21484, 21073, 22358, 32139, 35592, 3189, 185, 45, 62208, 24485, 23134, 23385,
    50121, 35669, 33772, 63684, 20819, 22098, 64599, 17803, 36112, 16388, 49155, 17801, 35836,
    3197, 32137, 35576, 5205, 62090, 30091, 44040, 49162, 33807, 369, 0, 8252, 10355, 2364, 5493,
    2235, 0, 35584, 63557, 49923, 50051, 15112, 32455, 35828, 60408, 15373, 29962, 35593, 63613,
    32003, 35324, 63613, 52203, 8236, 46607, 26304, 57537, 22275, 47462, 6, 46607, 152, 6624,
    26112, 65344, 26531, 9529, 30208, 9530, 60928, 9529, 63744,
];
