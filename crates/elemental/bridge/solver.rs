//! Environmental physics for CarpetEngine. No access to the campaign's
//! memory, clock, input, random state, or damage calculations.
use fs_thermal::diffusion::{FaceConductivityRule, FluxLaw};
use fs_thermal::evaporation::{
    EvaporationError, EvaporationLaw, EvaporationProperties, GasFilm, surface_flux,
};
use fs_vpm::{VortexParticle, advect, induced_velocity};
use std::cell::RefCell;

const N: usize = 26;
const AREA: usize = N * N;
const LIMIT: usize = 16;
const H: f64 = 1.5;
const DT: f64 = 1.0 / 30.0;
type Grid = [f32; AREA];

// One address per live patch, accessed by one browser thread. JS writes
// the first four planes before step(), reads the last four after return.
#[repr(C)]
struct Planes {
    heat: Grid,
    wet: Grid,
    east: Grid,
    south: Grid,
    u: Grid,
    v: Grid,
    conduction: Grid,
    evaporation: Grid,
}
impl Planes {
    const ZERO: Self = Self {
        heat: [0.; AREA],
        wet: [0.; AREA],
        east: [0.; AREA],
        south: [0.; AREA],
        u: [0.; AREA],
        v: [0.; AREA],
        conduction: [0.; AREA],
        evaporation: [0.; AREA],
    };
}

struct Patch {
    data: Planes,
    wake: Vec<VortexParticle>,
    // The moving funnel drives the wake but is located by the game.
    anchors: Vec<VortexParticle>,
    phase: f64,
    law: FluxLaw,
}

impl Patch {
    fn new() -> Self {
        Self {
            data: Planes::ZERO,
            wake: Vec::with_capacity(LIMIT),
            anchors: Vec::with_capacity(4),
            phase: 0.,
            law: FluxLaw::IsotropicTabulated {
                // Effective diffusivity per fixed step, in renderer units.
                knots: vec![
                    (0., 0.019),
                    (0.32, 0.028),
                    (1., 0.055),
                    (4., 0.092),
                    (8., 0.092),
                ],
                averaging: FaceConductivityRule::Kirchhoff,
            },
        }
    }
    fn shed(&mut self, p: VortexParticle) {
        if self.wake.len() >= LIMIT {
            self.wake.remove(0);
        }
        self.wake.push(p);
    }
    fn inject(&mut self, x: f64, z: f64, spin: f64, heat: f64) {
        if spin != 0. {
            // Clockwise circulation, and a smaller free eddy peeled off
            // the flank every fifth step. The narrow inflow stays radial.
            if self.anchors.len() < 4 {
                self.anchors.push(VortexParticle::new([x, z], -spin * 132.));
            }
            if (self.phase as u32).is_multiple_of(5) {
                let (s, c) = (self.phase * 0.43).sin_cos();
                self.shed(VortexParticle::new([x + 3.8 * c, z + 3.8 * s], -spin * 18.));
            }
        } else if heat > 0. {
            // Counter-rotating pairs roll away from the edge of a hot
            // impact. Each impact injects zero net circulation.
            for i in 0..3 {
                let (s, c) = (self.phase * 0.37 + i as f64 * std::f64::consts::TAU / 3.).sin_cos();
                for sign in [-1., 1.] {
                    let r = 1. + heat * 0.6;
                    self.shed(VortexParticle::new(
                        [x + r * c - sign * s, z + r * s + sign * c],
                        sign * 85. * heat.sqrt(),
                    ));
                }
            }
        }
    }
    fn evolve(&mut self, wx: f64, wz: f64) -> Result<u32, ()> {
        let free = self.wake.len();
        self.wake.append(&mut self.anchors);
        let count = self.wake.len();
        let b = &mut self.data;
        b.conduction.fill(0.);
        b.evaporation.fill(0.);
        b.u.fill(0.);
        b.v.fill(0.);
        let mut wet = 0;
        let mut transfers = 0;
        for j in 1..N - 1 {
            for i in 1..N - 1 {
                let k = j * N + i;
                if count != 0 {
                    let point = [(i as f64 - 13.) * H, (j as f64 - 13.) * H];
                    let [u, v] = induced_velocity(&self.wake, point, 1.32);
                    // Absorb circulation at the outer boundary and prevent
                    // transport through impermeable patch faces.
                    let taper = (i.min(j).min(N - 1 - i).min(N - 1 - j) as f64 / 3.).min(1.);
                    b.u[k] = (u * taper) as f32 * if u > 0. { b.east[k] } else { b.east[k - 1] };
                    b.v[k] = (v * taper) as f32 * if v > 0. { b.south[k] } else { b.south[k - N] };
                }
                let h = b.heat[k] as f64;
                for (n, face) in [(k + 1, b.east[k]), (k + N, b.south[k])] {
                    let other = b.heat[n] as f64;
                    if face == 0. || (h - other).abs() < 1.0e-6 {
                        continue;
                    }
                    let coeff = self.law.kirchhoff_mean_scalar(h, other).map_err(|_| ())?;
                    let q = ((other - h) * coeff) as f32 * face;
                    b.conduction[k] += q;
                    b.conduction[n] -= q;
                    transfers += 1;
                }
                if h > 0.001 && b.wet[k] > 0. {
                    let wind = (b.u[k] as f64 + wx).hypot(b.v[k] as f64 + wz);
                    let film = GasFilm {
                        total_pressure_pa: 101325.,
                        vapor_partial_pressure_pa: 2338.8,
                        temperature_k: 293.15,
                        mass_transfer_coefficient_m_s: 0.034 + 0.006 * wind.min(22.),
                    };
                    // Compress the game's uncalibrated heat scale into the
                    // sub-boiling interval supported by the film model.
                    let t = 293.15 + 78. * (1. - (-1.9 * h).exp());
                    let flux = surface_flux(&Water, t, film).map_err(|_| ())?;
                    let loss = (flux.latent_heat_flux_w_m2 * DT / 15000.).clamp(0., h * 0.23);
                    b.evaporation[k] = loss as f32 * b.wet[k];
                    wet += 1;
                }
            }
        }
        if free != 0 {
            let moved = advect(&self.wake, DT, 1.32);
            self.wake.clear();
            for mut p in moved.into_iter().take(free) {
                p.circulation *= 0.956;
                p.pos[0] += wx * DT;
                p.pos[1] += wz * DT;
                if p.circulation.abs() > 2. && p.pos[0].abs() < 17. && p.pos[1].abs() < 17. {
                    self.wake.push(p);
                }
            }
        } else {
            self.wake.clear();
        }
        self.phase += 1.;
        Ok((count as u32) | (wet << 6) | (transfers << 16))
    }
}

// Approximate saturation curve over 20–98 C. FrankenSim owns the
// film flux and latent-heat calculation. No bulk boiling simulation.
struct Water;
impl EvaporationLaw for Water {
    fn temperature_range_k(&self) -> [f64; 2] {
        [293., 372.]
    }
    fn properties(&self, t: f64) -> Result<EvaporationProperties, EvaporationError> {
        let c = t - 273.15;
        let p = 610.94 * (17.625 * c / (243.04 + c)).exp();
        Ok(EvaporationProperties {
            saturation_pressure_pa: p,
            saturation_pressure_derivative_pa_k: p * 17.625 * 243.04 / (243.04 + c).powi(2),
            latent_heat_j_kg: 2_501_000. - 2360. * c,
            liquid_density_kg_m3: 997.,
            molar_mass_kg_mol: 0.018015,
        })
    }
}

thread_local! {static PATCHES:RefCell<[Patch;3]>=RefCell::new(std::array::from_fn(|_|Patch::new()));}
#[unsafe(no_mangle)]
pub extern "C" fn reset(slot: usize) -> *mut f32 {
    PATCHES.with_borrow_mut(|p| {
        let r = &mut p[slot];
        r.wake.clear();
        r.anchors.clear();
        r.phase = 0.;
        r.data.heat.as_mut_ptr()
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn inject(slot: usize, x: f64, z: f64, spin: f64, heat: f64) {
    PATCHES.with_borrow_mut(|p| p[slot].inject(x, z, spin, heat));
}
#[unsafe(no_mangle)]
pub extern "C" fn step(slot: usize, wx: f64, wz: f64) -> u32 {
    PATCHES.with_borrow_mut(|p| p[slot].evolve(wx, wz).unwrap_or(u32::MAX))
}
