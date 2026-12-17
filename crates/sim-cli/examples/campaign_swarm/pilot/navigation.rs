//! Route over the wrapped map using the same ground, ceiling and material
//! queries as flight. The map is a planning aid. Every turn still goes
//! through ordinary movement and collision.
use super::{PlayerPose, Point, distance_squared};
use sim_core::{FlightWorld, MOVEMENT_REDIRECT_MASK, Position, Tile};
use std::{cmp::Reverse, collections::BinaryHeap};

#[derive(Default)]
pub struct Navigation {
    grid: Option<Grid>,
    route: Option<Route>,
}

struct Grid {
    costs: Vec<u8>,
    clear: bool,
}

struct Route {
    goal: Point,
    path: Vec<u16>,
    cursor: usize,
}

fn tile((x, y): Point) -> u16 {
    (y & 0xff00) | (x >> 8)
}

fn center(node: u16) -> Point {
    ((node << 8) | 128, (node & 0xff00) | 128)
}

fn difference(a: u16, b: u16) -> (u32, u32) {
    let [x, y] = a.to_le_bytes();
    let [u, v] = b.to_le_bytes();
    let gap = |a: u8, b: u8| u32::from(a.wrapping_sub(b).cast_signed().unsigned_abs());
    (gap(x, u), gap(y, v))
}

fn estimate(a: u16, b: u16) -> u32 {
    let (x, y) = difference(a, b);
    10 * x.max(y) + 4 * x.min(y)
}

impl Grid {
    fn sample(world: &impl FlightWorld) -> Self {
        let costs: Vec<_> = (0..=u16::MAX)
            .map(|node| {
                let (x, y) = center(node);
                let p = Position { x, y, z: 0 };
                if world.material_mask(p) == MOVEMENT_REDIRECT_MASK {
                    return 0;
                }
                let Some(roof) = world.ceiling_height(p) else {
                    return 1;
                };
                let [x, y] = node.to_le_bytes();
                let gap = i32::from(roof) - i32::from(world.ground_height(p));
                if world.angle_flags(Tile { x, y }) & 8 != 0 || gap < 640 {
                    0
                } else if gap < 960 {
                    65
                } else if gap < 1280 {
                    11
                } else {
                    1
                }
            })
            .collect();
        let clear = costs.iter().all(|&c| c == 1);
        Self { costs, clear }
    }

    fn path(&self, start: u16, goal: u16) -> Vec<u16> {
        let mut cost = vec![u32::MAX; 65536];
        let mut prev = vec![0; 65536];
        let mut closest = start;
        let mut queue = BinaryHeap::from([Reverse((estimate(start, goal), 0, start))]);
        cost[usize::from(start)] = 0;
        while let Some(Reverse((_, d, n))) = queue.pop() {
            if d != cost[usize::from(n)] {
                continue;
            }
            if estimate(n, goal) < estimate(closest, goal) {
                closest = n;
            }
            if n == goal {
                break;
            }
            let [x, y] = n.to_le_bytes();
            for dx in -1i8..=1 {
                for dy in -1i8..=1 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let u = x.wrapping_add_signed(dx);
                    let v = y.wrapping_add_signed(dy);
                    let m = u16::from_le_bytes([u, v]);
                    let idx = usize::from(m);
                    let weight = self.costs[idx];
                    if weight == 0 {
                        continue;
                    }
                    let diagonal = dx != 0 && dy != 0;
                    if diagonal
                        && [[u, y], [x, v]]
                            .iter()
                            .any(|&p| self.costs[usize::from(u16::from_le_bytes(p))] == 0)
                    {
                        continue;
                    }
                    let nd = d + if diagonal { 14 } else { 10 } + u32::from(weight) - 1;
                    if nd < cost[idx] {
                        cost[idx] = nd;
                        prev[idx] = n;
                        queue.push(Reverse((nd + estimate(m, goal), nd, m)));
                    }
                }
            }
        }
        // A building or a switch can sit inside a blocked tile. Approach
        // the closest reachable side instead of flying directly into a wall.
        let mut path = vec![closest];
        while closest != start {
            closest = prev[usize::from(closest)];
            path.push(closest);
        }
        path.reverse();
        path
    }
}

impl Navigation {
    pub fn waypoint(&mut self, pose: PlayerPose, goal: Point, world: &impl FlightWorld) -> Point {
        if distance_squared(pose, goal) < 512 * 512 {
            return goal;
        }
        let grid = self.grid.get_or_insert_with(|| Grid::sample(world));
        if grid.clear {
            return goal;
        }
        let here = tile((pose.x, pose.y));
        if let Some(route) = &mut self.route {
            let end = (route.cursor + 12).min(route.path.len());
            let nearby = route.cursor.saturating_sub(3)..end;
            route.cursor = nearby
                .min_by_key(|&i| estimate(here, route.path[i]))
                .unwrap();
        }
        if self.route.as_ref().is_none_or(|r| {
            estimate(tile(r.goal), tile(goal)) > 55 || estimate(here, r.path[r.cursor]) > 36
        }) {
            self.route = Some(Route {
                goal,
                path: grid.path(here, tile(goal)),
                cursor: 0,
            });
        }
        let route = self.route.as_ref().unwrap();
        if route.cursor + 3 >= route.path.len()
            && estimate(*route.path.last().unwrap(), tile(goal)) <= 55
        {
            return goal;
        }
        let next = (route.cursor + 3).min(route.path.len() - 1);
        center(route.path[next])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cave_field_uses_open_detours_and_wraps_at_the_seam() {
        let mut costs = vec![0; 65536];
        for x in [253_u8, 254, 255, 0, 1, 2, 3] {
            costs[usize::from(x)] = 65;
            costs[256 + usize::from(x)] = 1;
        }
        costs[253] = 1;
        costs[3] = 1;
        let grid = Grid {
            costs,
            clear: false,
        };
        let path = grid.path(253, 3);
        assert_eq!(path.last(), Some(&3));
        assert!(path.iter().all(|&n| grid.costs[usize::from(n)] == 1));
        assert!(path.contains(&256));
        assert_eq!(grid.path(253, 4).last(), Some(&3));
    }
}
