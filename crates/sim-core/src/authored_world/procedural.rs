//! Pure integer world generation; coordinates wrap on both axes.
use sim_definition::procedural::{ProceduralBiome, ProceduralWorldSpec};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProceduralHazard {
    None,
    Water,
    Lava,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProceduralPoiKind {
    CitadelSpawn,
    ManaShrine,
    FortFootprint,
    EnemyNest,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProceduralPoi {
    pub x: u16,
    pub y: u16,
    pub kind: ProceduralPoiKind,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GeneratedProceduralWorld {
    pub spec_hash: String,
    pub grid_size: u16,
    pub heightmap: Vec<u8>,
    pub hazards: Vec<ProceduralHazard>,
    pub ceiling: Option<Vec<u8>>,
    pub pois: Vec<ProceduralPoi>,
}
fn random(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}
fn distance(a: u16, b: u16, size: u16) -> u16 {
    let d = a.abs_diff(b);
    d.min(size - d)
}
/// Invalid specifications return an error before allocating terrain.
pub fn generate_procedural_world(
    spec: &ProceduralWorldSpec,
) -> Result<GeneratedProceduralWorld, &'static str> {
    spec.validate()?;
    let n = spec.grid_size;
    let mut rng = spec.seed;
    let islands: Vec<_> = (0..spec.island_count)
        .map(|_| {
            let x = (random(&mut rng) % u64::from(n)) as u16;
            let y = (random(&mut rng) % u64::from(n)) as u16;
            let radius = u32::from(n) / 8 + (random(&mut rng) % u64::from(n / 6)) as u32;
            (x, y, radius)
        })
        .collect();
    let mut heights = Vec::with_capacity(usize::from(n) * usize::from(n));
    let mut hazards = Vec::with_capacity(heights.capacity());
    let mut ceiling =
        (spec.biome == ProceduralBiome::Cavern).then(|| Vec::with_capacity(heights.capacity()));
    for y in 0..n {
        for x in 0..n {
            let mut relief = 0_u32;
            for &(cx, cy, radius) in &islands {
                let dx = u32::from(distance(x, cx, n));
                let dy = u32::from(distance(y, cy, n));
                let d2 = dx * dx + dy * dy;
                let r2 = radius * radius;
                let peak = 96 * r2.saturating_sub(d2) / r2;
                relief = relief.max(peak);
            }
            let base = match spec.biome {
                ProceduralBiome::Archipelago | ProceduralBiome::Caldera => {
                    u32::from(spec.sea_level).saturating_sub(20)
                }
                ProceduralBiome::Cavern | ProceduralBiome::Highland => {
                    u32::from(spec.sea_level) + 4
                }
            };
            let height = (base + relief).min(223) as u8;
            heights.push(height);
            hazards.push(if height <= spec.sea_level {
                if spec.biome == ProceduralBiome::Caldera {
                    ProceduralHazard::Lava
                } else {
                    ProceduralHazard::Water
                }
            } else {
                ProceduralHazard::None
            });
            if let Some(ceiling) = &mut ceiling {
                ceiling.push(height.saturating_add(32));
            }
        }
    }
    let mut candidates: Vec<usize> = hazards
        .iter()
        .enumerate()
        .filter_map(|(i, h)| (*h == ProceduralHazard::None).then_some(i))
        .collect();
    if candidates.len() < usize::from(spec.poi_count) {
        return Err("not enough dry terrain for points of interest");
    }
    let mut pois = Vec::with_capacity(usize::from(spec.poi_count));
    for i in 0..usize::from(spec.poi_count) {
        let j = i + (random(&mut rng) % (candidates.len() - i) as u64) as usize;
        candidates.swap(i, j);
        let cell = candidates[i];
        let kind = if i == 0 {
            ProceduralPoiKind::CitadelSpawn
        } else {
            match (i - 1) % if spec.voxel_forts { 3 } else { 2 } {
                0 => ProceduralPoiKind::ManaShrine,
                1 if spec.voxel_forts => ProceduralPoiKind::FortFootprint,
                _ => ProceduralPoiKind::EnemyNest,
            }
        };
        pois.push(ProceduralPoi {
            x: (cell % usize::from(n)) as u16,
            y: (cell / usize::from(n)) as u16,
            kind,
        });
    }
    Ok(GeneratedProceduralWorld {
        spec_hash: spec.spec_hash(),
        grid_size: n,
        heightmap: heights,
        hazards,
        ceiling,
        pois,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn authored_world_procedural_is_repeatable_and_bounded() {
        for biome in [
            ProceduralBiome::Archipelago,
            ProceduralBiome::Caldera,
            ProceduralBiome::Cavern,
            ProceduralBiome::Highland,
        ] {
            for grid_size in [64, 256] {
                let mut s = ProceduralWorldSpec {
                    seed: 42,
                    biome,
                    grid_size,
                    island_count: 5,
                    sea_level: 40,
                    poi_count: 12,
                    voxel_forts: true,
                };
                let a = generate_procedural_world(&s).unwrap();
                assert_eq!(a, generate_procedural_world(&s).unwrap());
                if biome == ProceduralBiome::Archipelago && grid_size == 64 {
                    use sha2::{Digest, Sha256};
                    assert_eq!(
                        format!("{:x}", Sha256::digest(&a.heightmap)),
                        "9d26d928871fa5bb2d0ec7110de8c44983687caba5a814003b9e7a320fd06155"
                    );
                }
                assert_eq!(a.heightmap.len(), usize::from(grid_size).pow(2));
                assert_eq!(a.ceiling.is_some(), biome == ProceduralBiome::Cavern);
                assert!(a.pois.iter().all(|p| a.hazards
                    [usize::from(p.y) * usize::from(grid_size) + usize::from(p.x)]
                    == ProceduralHazard::None));
                assert_eq!(
                    a.pois
                        .iter()
                        .map(|p| (p.x, p.y))
                        .collect::<std::collections::BTreeSet<_>>()
                        .len(),
                    12
                );
                s.seed += 1;
                assert_ne!(
                    a.heightmap,
                    generate_procedural_world(&s).unwrap().heightmap
                );
            }
        }
    }
}
