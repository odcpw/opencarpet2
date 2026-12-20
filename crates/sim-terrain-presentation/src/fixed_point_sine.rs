/// Rounded 16.16 sine for a 2,048-step turn, with a quarter-turn suffix
/// so callers can look up cosine by adding 512 to the same angle.
pub const SIN_16_16: [i32; 2560] = sine_table();

const fn sine_table() -> [i32; 2560] {
    let mut table = [0; 2560];
    let mut index = 0;
    while index < table.len() {
        let phase = index % 2048;
        let quadrant = phase / 512;
        let offset = phase % 512;
        let quarter = if quadrant % 2 == 0 {
            offset
        } else {
            512 - offset
        };
        let radians = quarter as f64 * (std::f64::consts::FRAC_PI_2 / 512.0);
        let magnitude = (sin_first_quadrant(radians) * 65_536.0 + 0.5) as i32;
        table[index] = if quadrant < 2 { magnitude } else { -magnitude };
        index += 1;
    }
    table
}

// Taylor series through x^15 on [0, pi/2]. The next term is below 7e-12.
const fn sin_first_quadrant(radians: f64) -> f64 {
    let square = radians * radians;
    let mut term = radians;
    let mut sum = term;
    let mut power = 3;
    while power <= 15 {
        term *= -square / ((power - 1) * power) as f64;
        sum += term;
        power += 2;
    }
    sum
}
