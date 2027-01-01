//! Régulation : transforme une température en fréquence autorisée, sans à-coups.
//!
//! La version 2 tombait d'un coup au minimum puis remontait en 70 s : le jeu saccadait.
//! Ici la fréquence glisse vers une température cible, un peu sous la limite.

pub const LIMIT: f64 = 82.0;

/// Écart entre la limite et la température visée.
const MARGIN: f64 = 3.0;
/// Part de la plage de fréquences, par °C de hausse en une seconde.
const KP: f64 = 0.03;
/// Part de la plage de fréquences, par °C d'écart et par seconde.
const KI: f64 = 0.006;
const MAX_UP: f64 = 0.03;
const MAX_DOWN: f64 = 0.06;
/// Baisse permise quand la limite sera atteinte dans quelques secondes.
const FAST_DOWN: f64 = 0.3;
const LOOK_AHEAD: f64 = 3.0;
/// Une hausse d'une seule seconde est souvent une secousse du capteur : sous la moitié de la plage, freinage doux.
const JOLT_DOWN: f64 = 0.03;
/// Après une alerte, on reste un peu sous la fréquence en cause, pour ne pas faire du yoyo.
const JOLT_BACK: f64 = 0.03;
/// Après un dépassement, on reste sous la fréquence en cause, puis on la retente environ 10 min plus tard.
/// Certains processeurs bondissent de 20 °C en une seconde au-delà d'une fréquence : rien ne peut l'anticiper.
const STEP_BACK: f64 = 0.05;
/// Des pics répétés ne doivent pas enfermer le jeu au plancher : la mémoire garde ce quart de la plage.
const LEARNED_MIN: f64 = 0.25;
/// Un pic de turbo dure 1 à 2 s. Il faut dépasser la limite plus longtemps pour passer sous le plancher.
const SUSTAINED: u32 = 3;
const FORGET: f64 = STEP_BACK / 600.0;
/// Bien plus frais que la cible, le pic était passager (chargement d'une partie) : on l'oublie en 1 min.
const COOL: f64 = 8.0;
const FORGET_COOL: f64 = STEP_BACK / 60.0;

/// Bornes du moment, en MHz : elles changent entre le bureau et le jeu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    /// Fréquence en dessous de laquelle on ne descend pas, sauf si la limite est atteinte.
    pub floor: i32,
    pub ceiling: i32,
}

pub struct Regulator {
    /// Fréquence autorisée, en MHz.
    pub level: i32,
    pub max: i32,
    min: i32,
    safe: i32,
    limit: f64,
    exact: f64,
    smooth: Option<f64>,
    last: Option<f64>,
    learned: f64,
    hot: u32,
    rising: bool,
}

impl Regulator {
    /// `safe` : fréquence prudente quand le capteur ne répond plus.
    /// Nouvelle limite en cours de route : ce qui a été appris avec l'ancienne ne vaut plus.
    pub fn set_limit(&mut self, limit: f64) {
        (self.limit, self.learned, self.hot) = (limit, self.max as f64, 0);
    }

    pub fn new(min: i32, max: i32, safe: i32, limit: f64) -> Self {
        Self { level: max, max, min, safe: safe.clamp(min, max), limit, exact: max as f64, smooth: None, last: None, learned: max as f64, hot: 0, rising: false }
    }

    /// Un pas par seconde.
    pub fn update(&mut self, temp: Option<f64>, range: Range) -> i32 {
        let (min, max) = (self.min as f64, self.max as f64);
        let floor = (range.floor as f64).clamp(min, max);
        let cool = self.smooth.is_some_and(|t| t < self.limit - MARGIN - COOL);
        self.learned = (self.learned + if cool { FORGET_COOL } else { FORGET } * (max - min)).min(max);
        // Au bureau le turbo est coupé : un pic n'y apprend rien sur la fréquence à éviter en jeu.
        let turbo = range.ceiling >= self.max;
        if turbo && temp.is_some_and(|t| t >= self.limit) && self.last.is_some_and(|t| t < self.limit) {
            self.learned = self.learned.min(self.exact - STEP_BACK * (max - min)).max(floor + LEARNED_MIN * (max - floor));
        }
        self.hot = if temp.is_some_and(|t| t >= self.limit) { self.hot + 1 } else { 0 };
        let ceiling = (range.ceiling as f64).min(self.learned).clamp(min, max);
        let floor = floor.min(ceiling);
        self.exact = self.exact.min(ceiling);
        let Some(t) = temp else {
            (self.smooth, self.last) = (None, None);
            self.exact = self.exact.min(self.safe as f64);
            return self.round();
        };
        let old = self.smooth.unwrap_or(t);
        let smooth = old + 0.5 * (t - old);
        self.smooth = Some(smooth);

        // Le capteur grimpe vite au début d'une scène chargée : on freine avant d'arriver à la limite.
        // On suit la tendance lissée : d'une seconde à l'autre, le capteur saute de 5 °C sans raison.
        let predicted = t + LOOK_AHEAD * (smooth - old).max(0.0);
        self.last = Some(t);

        let gap = self.limit - MARGIN - smooth;
        let mut change = (KI * gap - KP * (smooth - old)).clamp(-MAX_DOWN, MAX_UP);
        if predicted < self.limit - MARGIN {
            // PC frais : une hausse de quelques degrés est normale. Freiner ici faisait saccader le jeu.
            change = change.max(0.0);
        }
        let warned = std::mem::replace(&mut self.rising, predicted >= self.limit - 1.0);
        if t >= self.limit {
            change = change.min(-0.15).min(-(0.04 * (predicted - self.limit + 2.0)).min(FAST_DOWN));
        } else if self.rising {
            let most = if warned || t >= self.limit - MARGIN {
                FAST_DOWN
            } else {
                // Tout en haut de la plage, il y a de quoi couper fort sans que le jeu le sente.
                let middle = (floor + max) * 0.5;
                ((self.exact - middle) / (max - min)).clamp(JOLT_DOWN, FAST_DOWN)
            };
            change = change.min(-(0.04 * (predicted - self.limit + 2.0)).min(most));
            if turbo && !warned {
                self.learned = self.learned.min(self.exact - JOLT_BACK * (max - min)).max(floor + LEARNED_MIN * (max - floor));
            }
        }
        if self.hot < SUSTAINED && self.exact >= floor {
            self.exact = (self.exact + change * (max - min)).clamp(floor, ceiling);
        } else {
            // La limite passe avant le confort de jeu. Même ici, on cherche l'équilibre par petits pas :
            // tomber au minimum d'un coup figerait l'image.
            let slowest = if t >= self.limit + 3.0 { MAX_DOWN } else { MAX_DOWN / 2.0 };
            self.exact = (self.exact + change.max(-slowest) * (max - min)).clamp(min, ceiling);
        }
        self.round()
    }

    fn round(&mut self) -> i32 {
        self.level = self.exact.round() as i32;
        self.level
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESKTOP: Range = Range { floor: 800, ceiling: 2300 };
    const GAME: Range = Range { floor: 1900, ceiling: 5100 };

    fn cpu() -> Regulator {
        Regulator::new(800, 5100, 1500, LIMIT)
    }

    /// PC portable simplifié : la chaleur monte plus vite que la fréquence.
    /// `load(i)` : température d'équilibre à pleine vitesse pendant la seconde i, en °C.
    fn play(range: Range, seconds: usize, load: impl Fn(usize) -> f64) -> Vec<(f64, i32)> {
        let mut r = cpu();
        r.update(Some(55.0), DESKTOP); // le jeu se lance depuis le bureau
        let mut t = 55.0;
        (0..seconds)
            .map(|i| {
                let f = r.level as f64 / 5100.0;
                // Un processeur limite lui-même sa puissance : l'équilibre ne dépasse pas 150 °C ici.
                t += ((40.0 + (load(i) - 40.0) * f.powf(1.6)).min(150.0) - t) * 0.08;
                (t, r.update(Some(t), range))
            })
            .collect()
    }

    fn hottest(run: &[(f64, i32)]) -> f64 {
        run.iter().map(|x| x.0).fold(0.0, f64::max)
    }

    #[test]
    fn froid_tout_le_turbo_en_jeu() {
        let mut r = cpu();
        for _ in 0..60 {
            r.update(Some(60.0), GAME);
        }
        assert_eq!(r.level, 5100);
    }

    #[test]
    fn bureau_sans_turbo() {
        assert_eq!(cpu().update(Some(50.0), DESKTOP), 2300);
    }

    #[test]
    fn baisse_douce_quand_la_chaleur_monte_normalement() {
        let mut r = cpu();
        let mut before = r.level;
        for t in [74.0, 75.0, 76.0, 77.0, 78.0, 79.0, 80.0, 80.0, 79.0] {
            let now = r.update(Some(t), GAME);
            assert!(before - now <= (5100 - 800) * 12 / 100, "{before} -> {now}");
            before = now;
        }
    }

    #[test]
    fn pic_soudain_sans_passer_sous_le_plancher() {
        // Le freinage est fort, mais le jeu garde toujours de quoi afficher ses images.
        let mut r = cpu();
        for t in [60.0, 68.0, 76.0, 81.0, 81.9, 81.9, 81.9, 81.9] {
            assert!(r.update(Some(t), GAME) >= GAME.floor);
        }
    }

    #[test]
    fn jeu_stable_sous_la_limite_et_sans_yoyo() {
        // Charge lourde, avec une scène plus chargée toutes les 47 s.
        let run = play(GAME, 900, |i| if i % 47 < 5 { 165.0 } else { 150.0 });
        assert!(hottest(&run) < LIMIT, "{:.1}", hottest(&run));
        let steady = &run[300..];
        let (low, high) = steady.iter().fold((i32::MAX, 0), |(l, h), x| (l.min(x.1), h.max(x.1)));
        assert!(high - low < 900, "{low} à {high} MHz");
        let mean = steady.iter().map(|x| x.0).sum::<f64>() / steady.len() as f64;
        assert!((77.0..81.0).contains(&mean), "{mean:.1} °C");
    }

    #[test]
    fn menu_puis_grosse_bagarre() {
        // Cinq minutes au frais, donc plein turbo, puis charge maximale d'un coup.
        let run = play(GAME, 900, |i| if i < 300 { 70.0 } else { 150.0 });
        assert_eq!(run[299].1, 5100);
        assert!(hottest(&run) < LIMIT, "{:.1}", hottest(&run));
        assert!(run.iter().all(|(_, mhz)| *mhz >= GAME.floor));
    }

    #[test]
    fn la_limite_passe_avant_le_plancher_de_jeu() {
        let mut r = cpu();
        for _ in 0..60 {
            r.update(Some(83.0), GAME);
        }
        assert_eq!(r.level, 800);
        for _ in 0..20 {
            r.update(Some(72.0), GAME);
        }
        assert!(r.level >= GAME.floor, "{}", r.level);
    }

    #[test]
    fn pc_trop_chaud_meme_au_plancher_sans_yoyo() {
        // À 1 900 MHz ce PC dépasserait 82 °C : il faut descendre plus bas, mais sans effondrement.
        let run = play(GAME, 900, |_| 260.0);
        let steady = &run[200..];
        let (low, high) = steady.iter().fold((i32::MAX, 0), |(l, h), x| (l.min(x.1), h.max(x.1)));
        assert!(high - low < 150, "{low} à {high} MHz");
        assert!(run.iter().all(|x| x.1 > 1200), "{:?}", run.iter().map(|x| x.1).min());
        assert!(hottest(steady) < LIMIT, "{:.1}", hottest(steady));
        assert!(hottest(&run) < LIMIT + 3.0, "{:.1}", hottest(&run));
    }

    #[test]
    fn capteur_perdu_frequence_prudente() {
        assert_eq!(cpu().update(None, GAME), 1500);
    }

    /// Version 2, gardée ici seulement pour comparer : un pourcentage de la fréquence de base.
    fn version_2(level: &mut i32, cool: &mut u32, t: f64) {
        if t < LIMIT - 9.0 {
            *cool += 1;
            if *cool >= 3 {
                (*level, *cool) = (*level + 3, 0);
            }
        } else {
            *cool = 0;
            if t >= LIMIT - 2.0 {
                *level = 30;
            } else if t > LIMIT - 5.0 {
                *level -= ((t - LIMIT + 5.0) * 2.0).ceil() as i32 * 3;
            }
        }
        *level = (*level).clamp(30, 99);
    }

    /// Le défaut de la version 2 : une seule seconde à 81 °C, dans une partie stable à 72 °C.
    /// "cargo test pic_d_une_seconde -- --nocapture" affiche le CSV du graphique.
    #[test]
    fn pic_d_une_seconde() {
        let temp = |i: usize| if i == 10 { 81.0 } else { 72.0 };
        let mut new = cpu();
        new.update(Some(72.0), Range { floor: GAME.floor, ceiling: 2300 });
        let (mut level, mut cool) = (99, 0);
        let (mut old_slow, mut new_slow) = (0, 0);
        println!("second,temp,v2_mhz,v3_mhz");
        for i in 0..100 {
            version_2(&mut level, &mut cool, temp(i));
            // Même plafond pour les deux : la version 2 n'autorisait pas le turbo.
            let (old, now) = (level * 2300 / 100, new.update(Some(temp(i)), Range { floor: GAME.floor, ceiling: 2300 }));
            println!("{i},{},{old},{now}", temp(i));
            old_slow += (old < 1800) as i32;
            new_slow += (now < 1800) as i32;
        }
        assert!(old_slow > 40, "{old_slow}");
        assert_eq!(new_slow, 0);
    }

    #[test]
    fn longue_partie_chaude_apres_un_menu_au_frais() {
        let run = play(GAME, 900, |i| if i < 60 { 70.0 } else if i % 90 < 8 { 230.0 } else { 200.0 });
        assert!(hottest(&run) < LIMIT + 3.0, "{:.1}", hottest(&run));
        assert!(run[90..].iter().all(|x| x.0 < LIMIT), "{:.1}", hottest(&run[90..]));
        assert!(run.iter().all(|x| x.1 > 1500), "{:?}", run.iter().map(|x| x.1).min());
    }

    #[test]
    fn nouvelle_limite_suivie_tout_de_suite() {
        let mut r = cpu();
        for _ in 0..60 {
            r.update(Some(75.0), GAME);
        }
        let before = r.level;
        r.set_limit(70.0);
        r.update(Some(75.0), GAME);
        assert!(r.level < before, "{before} -> {}", r.level);
        r.set_limit(90.0);
        for _ in 0..60 {
            r.update(Some(75.0), GAME);
        }
        assert_eq!(r.level, before);
    }

    #[test]
    fn retient_la_frequence_qui_fait_bondir_la_temperature() {
        // Relevé dans une vraie partie : 72 °C jusqu'à 3,4 GHz, puis 91 °C et 95 °C.
        let mut r = cpu();
        r.update(Some(55.0), DESKTOP);
        let mut spikes = 0;
        let mut t = 72.0;
        for _ in 0..1000 {
            let before = t;
            let mhz = r.update(Some(t), GAME);
            t = if mhz < 3400 { 72.0 } else if before < 80.0 { 91.0 } else { 95.0 };
            spikes += (t >= LIMIT && before < LIMIT) as i32;
        }
        assert!(spikes <= 3, "{spikes}"); // 45 dans la vraie partie, sans cette mémoire
        assert!(r.level > 3000, "{}", r.level);
    }

    #[test]
    fn pas_de_freinage_quand_le_pc_est_frais() {
        // Températures relevées en jeu : elles sautent de quelques degrés, loin de la limite.
        let mut r = cpu();
        r.update(Some(60.0), DESKTOP);
        let mut before = r.level;
        for t in [60.1, 64.1, 61.1, 66.1, 62.1, 60.1, 65.1, 68.1, 63.1, 61.1, 66.1, 70.1].repeat(20) {
            let now = r.update(Some(t), GAME);
            assert!(now >= before, "{t} °C : {before} -> {now}");
            before = now;
        }
        assert_eq!(r.level, 5100);
    }

    /// Rejoue les températures d'un vrai journal : BRIDETEMP_JOURNAL=journal.csv cargo test rejoue -- --ignored --nocapture
    #[test]
    #[ignore = "demande un journal enregistré en jeu"]
    fn rejoue_un_journal() {
        let text = std::fs::read_to_string(std::env::var("BRIDETEMP_JOURNAL").unwrap()).unwrap();
        let mut r = cpu();
        let (mut drops, mut cool_drops, mut sum, mut n, mut low) = (0, 0, 0, 0, i32::MAX);
        for line in text.lines().skip(1) {
            let v: Vec<&str> = line.split(',').collect();
            let game = v[5] == "1";
            let before = r.level;
            let now = r.update(v[1].parse().ok(), if game { GAME } else { DESKTOP });
            if game {
                cool_drops += (before - now >= 200 && v[1].parse().is_ok_and(|t: f64| t < 75.0)) as i32;
                (drops, sum, n, low) = (drops + (before - now >= 200) as i32, sum + now, n + 1, low.min(now));
            }
        }
        println!("baisses de 200 MHz ou plus : {drops}, dont {cool_drops} sous 75 °C, moyenne : {} MHz, minimum : {low} MHz", sum / n.max(1));
    }

    /// Rejoue la charge d'une vraie partie (version 3.6) avec l'ancien turbo supposé, puis avec le vrai.
    /// Modèle simplifié : la chaleur au-dessus de 45 °C suit la fréquence à la puissance 2,5.
    #[test]
    #[ignore = "demande un journal enregistré en jeu"]
    fn simule_une_partie() {
        const GUESS: i32 = 3456; // ce que croyait la 3.6
        const FREE: f64 = 4300.0; // fréquence mesurée sans plafond
        let text = std::fs::read_to_string(std::env::var("BRIDETEMP_JOURNAL").unwrap()).unwrap();
        let heat = |mhz: i32, max: i32| (if mhz >= max { FREE } else { (mhz as f64).min(FREE) } / 3300.0).powf(2.5);
        let rows: Vec<Vec<f64>> = text.lines().skip(1).map(|l| l.split(',').map(|v| v.parse().unwrap_or(0.0)).collect()).collect();
        // Charge de chaque seconde : la température suit le plafond de la seconde précédente.
        // Juste après une forte baisse, la chaleur restante fausse le calcul : on garde la charge d'avant.
        let (mut loads, mut wait, mut known) = (vec![], 0, 20.0);
        for w in rows.windows(2).filter(|w| w[1][5] == 1.0) {
            wait = if w[0][2] - w[1][2] >= 200.0 { 10 } else { wait - 1 };
            if wait <= 0 {
                known = (w[1][1] - 45.0) / heat(w[0][2] as i32, GUESS);
            }
            loads.push(known);
        }
        for max in [GUESS, 5091] {
            let range = Range { floor: 1843, ceiling: max };
            let mut r = Regulator::new(806, max, 1382, LIMIT);
            r.update(Some(55.0), Range { floor: 1152, ceiling: 2304 });
            let run: Vec<(f64, i32, f64)> = loads.iter().map(|load| {
                let t = (45.0 + load * heat(r.level, max)).min(95.0);
                let real = if r.level >= max { FREE } else { (r.level as f64).min(FREE) };
                (t, r.update(Some(t), range), real)
            }).skip(180).collect();
            if let Ok(f) = std::env::var("BRIDETEMP_SORTIE") {
                std::fs::write(format!("{f}-{max}.csv"), run.iter().map(|x| format!("{:.1},{}\n", x.0, x.1)).collect::<String>()).unwrap();
            }
            let n = run.len() as f64;
            println!("turbo {max} : {:.1} °C en moyenne, {:.1} au plus, {} s à 82 °C ou plus, {:.0} MHz, {} baisses de 200 MHz ou plus",
                run.iter().map(|x| x.0).sum::<f64>() / n, run.iter().map(|x| x.0).fold(0.0, f64::max),
                run.iter().filter(|x| x.0 >= LIMIT).count(), run.iter().map(|x| x.2).sum::<f64>() / n,
                run.windows(2).filter(|w| w[0].1 - w[1].1 >= 200).count());
        }
    }

    #[test]
    fn un_pic_au_chargement_ne_bride_pas_toute_la_partie() {
        // Mesuré avec la 3.6 : un pic au chargement, puis 13 MHz de plus par minute, à 66 °C.
        let mut r = cpu();
        r.update(Some(55.0), DESKTOP);
        for t in [70.0, 84.0, 88.0, 76.0] {
            r.update(Some(t), GAME);
        }
        for _ in 0..300 {
            r.update(Some(66.0), GAME);
        }
        assert!(r.level > 3500, "{}", r.level);
    }

    #[test]
    fn des_pics_repetes_n_enferment_pas_le_jeu_au_plancher() {
        // 2 s à 93 °C toutes les 20 s, quelle que soit la fréquence : le pire cas pour la mémoire.
        let mut r = cpu();
        r.update(Some(60.0), DESKTOP);
        let levels: Vec<i32> =
            (0..1200).map(|i| r.update(Some(if i % 20 < 2 { 93.0 } else { 68.0 }), GAME)).collect();
        assert!(levels.iter().all(|l| *l >= GAME.floor), "{:?}", levels.iter().min());
        let mean = levels[600..].iter().sum::<i32>() / 600;
        assert!(mean > 2300, "{mean}"); // au moins la fréquence de base
    }

    #[test]
    fn un_pic_au_bureau_ne_bride_pas_la_partie_suivante() {
        // Mesuré : un pic avant la partie bloquait le jeu vers 2 400 MHz pendant 25 minutes, à 58 °C.
        let mut r = cpu();
        for t in [60.0, 84.0, 66.0, 60.0] {
            r.update(Some(t), DESKTOP);
        }
        for _ in 0..40 {
            r.update(Some(60.0), GAME);
        }
        assert_eq!(r.level, 5100);
    }
}
