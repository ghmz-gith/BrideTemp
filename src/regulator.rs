//! Régulation : transforme une température en niveau de bridage.

pub const LIMIT: f64 = 82.0;

pub struct Regulator {
    pub level: i32,
    pub max: i32,
    min: i32,
    safe: i32,
    step: i32,
    limit: f64,
    cool: u32,
}

impl Regulator {
    pub fn new(min: i32, max: i32, safe: i32, step: i32, limit: f64) -> Self {
        Self { level: max, max, min, safe: safe.min(max), step, limit, cool: 0 }
    }

    /// Réduit dès -5 °C sous la limite, bridage minimum à -2 °C, relâche doucement sous -9 °C.
    /// `None` : capteur illisible, on se met à un niveau prudent.
    pub fn update(&mut self, temp: Option<f64>) -> i32 {
        let Some(t) = temp else {
            self.cool = 0;
            self.level = self.level.min(self.safe);
            return self.level;
        };
        let target = self.limit - 5.0;
        if t < self.limit - 9.0 {
            self.cool += 1;
            if self.cool >= 3 {
                self.level += self.step;
                self.cool = 0;
            }
        } else {
            self.cool = 0;
            if t >= self.limit - 2.0 {
                self.level = self.min;
            } else if t > target {
                self.level -= ((t - target) * 2.0).ceil() as i32 * self.step;
            }
        }
        self.level = self.level.clamp(self.min, self.max);
        self.level
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cpu() -> Regulator {
        Regulator::new(30, 99, 60, 3, LIMIT)
    }

    #[test]
    fn froid_aucun_bridage() {
        let mut r = cpu();
        for _ in 0..20 {
            r.update(Some(60.0));
        }
        assert_eq!(r.level, 99);
    }

    #[test]
    fn reduction_puis_urgence_puis_relachement() {
        let mut r = cpu();
        assert_eq!(r.update(Some(78.0)), 93);
        assert_eq!(r.update(Some(80.0)), 30);
        for _ in 0..3 {
            r.update(Some(70.0));
        }
        assert_eq!(r.level, 33);
    }

    #[test]
    fn capteur_perdu_niveau_prudent() {
        assert_eq!(cpu().update(None), 60);
    }

    #[test]
    fn simulation_reste_sous_la_limite() {
        // Sans bridage, ce modèle thermique monterait à 105 °C.
        let (mut r, mut t) = (cpu(), 50.0);
        for _ in 0..600 {
            t += (30.0 + 75.0 * r.level as f64 / 99.0 - t) * 0.08;
            r.update(Some(t));
            assert!(t < LIMIT, "{t}");
        }
    }
}
