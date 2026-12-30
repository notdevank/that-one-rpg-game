//! Deterministic dynamic weather simulation for the smooth-terrain RPG (std-only core).
//!
//! The system is a pure, save-friendly state machine with no Bevy or rendering code:
//!
//! * **Biome profiles** ([`BiomeWeatherProfile`]) give each of the nine smooth-terrain
//!   biomes its own weighted weather palette (e.g. alpine snow/blizzards, rainforest
//!   rain/thunderstorms, marsh mist, desert dust storms, woodland gales) plus local
//!   modifiers for temperature, precipitation, fog, wind, dust and lightning.
//! * **A spatial weather field**: the world is divided into [`WEATHER_CELL_PX`] cells.
//!   Each cell rolls a kind per [`WEATHER_EPOCH_SECS`] epoch (from the biome at the cell
//!   centre and the daypart bias) using a **semi-Markov persistence gate**, so a cell
//!   keeps its weather for a geometric run of epochs instead of reshuffling every two
//!   minutes. Sampling at a world position bilinearly blends the four surrounding cells,
//!   which makes fronts drift smoothly as the explorer walks across cell borders.
//! * **Day/night coupling** ([`Daypart`]) biases dawn mist, afternoon thunderstorms and
//!   desert dust, quieter nights, etc.
//! * **Smooth transitions**: [`WeatherState::step`] eases every parameter toward the
//!   resolved target with its own time constant (clouds are slow, gusts fast), updates
//!   temperature, and integrates persistent ground state (`wetness`, `snow_cover`).
//! * **Lightning**: a deterministic, photosensitivity-capped storm scheduler produces
//!   short double/single flashes with a minimum gap and a low peak brightness.
//!
//! Everything is a pure function of `(seed, world position, epoch, daypart)` except the
//! explicitly stateful smoothing, ground soak and lightning timers, which live in
//! [`WeatherState`] (plain `Clone + PartialEq` data: suitable as a save snapshot).

use terrain_smooth::Biome;
use terrain_smooth::hash::{hash3, mix64};

/// World-space size of one weather cell (px). Larger than a biome border (~100–220 px)
/// and smaller than a macro region (10,240 px), so several cells span any biome.
pub const WEATHER_CELL_PX: f32 = 1536.0;
/// Seconds per weather epoch. Combined with each biome's persistence gate this gives
/// multi-minute spells (mean ~7–10 min) that outlast the 5-minute day cycle.
pub const WEATHER_EPOCH_SECS: f32 = 180.0;
/// Largest simulation step accepted by [`WeatherState::step`] (seconds).
pub const MAX_STEP_SECS: f32 = 0.25;
/// Peak lightning flash envelope value (0..1 uniform sent to the overlay shader). Kept
/// deliberately modest: the overlay adds a cool blue-white pulse, never a full whiteout.
pub const LIGHTNING_FLASH_MAX: f32 = 0.34;
/// Hard minimum between lightning strike starts (seconds), independent of storm strength.
pub const LIGHTNING_MIN_GAP_SECS: f32 = 3.0;

/// Weather kinds shown in the HUD and selected by each biome's weight table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum WeatherKind {
    Clear,
    Fair,
    Overcast,
    Mist,
    Drizzle,
    Rain,
    Thunderstorm,
    Snow,
    Blizzard,
    DustStorm,
    Gale,
}

impl WeatherKind {
    pub const COUNT: usize = 11;
    pub const ALL: [WeatherKind; Self::COUNT] = [
        WeatherKind::Clear,
        WeatherKind::Fair,
        WeatherKind::Overcast,
        WeatherKind::Mist,
        WeatherKind::Drizzle,
        WeatherKind::Rain,
        WeatherKind::Thunderstorm,
        WeatherKind::Snow,
        WeatherKind::Blizzard,
        WeatherKind::DustStorm,
        WeatherKind::Gale,
    ];

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[inline]
    pub const fn from_index(i: usize) -> Self {
        Self::ALL[if i < Self::COUNT { i } else { 0 }]
    }

    pub const fn name(self) -> &'static str {
        match self {
            WeatherKind::Clear => "Clear",
            WeatherKind::Fair => "Fair",
            WeatherKind::Overcast => "Overcast",
            WeatherKind::Mist => "Mist",
            WeatherKind::Drizzle => "Drizzle",
            WeatherKind::Rain => "Rain",
            WeatherKind::Thunderstorm => "Thunderstorm",
            WeatherKind::Snow => "Snow",
            WeatherKind::Blizzard => "Blizzard",
            WeatherKind::DustStorm => "Dust Storm",
            WeatherKind::Gale => "Gale",
        }
    }

    /// Cyclic next kind for the `X` preview override.
    pub const fn next(self) -> Self {
        Self::from_index((self.index() + 1) % Self::COUNT)
    }

    /// Parse a case-insensitive env/debug name (also accepts a few friendly aliases).
    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "clear" | "sunny" => Some(WeatherKind::Clear),
            "fair" | "partly_cloudy" | "breezy" => Some(WeatherKind::Fair),
            "overcast" | "cloudy" => Some(WeatherKind::Overcast),
            "mist" | "fog" | "misty" => Some(WeatherKind::Mist),
            "drizzle" => Some(WeatherKind::Drizzle),
            "rain" | "rainy" => Some(WeatherKind::Rain),
            "thunderstorm" | "storm" | "thunder" => Some(WeatherKind::Thunderstorm),
            "snow" | "snowfall" => Some(WeatherKind::Snow),
            "blizzard" | "snow_squall" | "squall" => Some(WeatherKind::Blizzard),
            "dust" | "dust_storm" | "duststorm" => Some(WeatherKind::DustStorm),
            "gale" | "wind" | "windy" => Some(WeatherKind::Gale),
            _ => None,
        }
    }

    /// Target parameters and temperature offset for this kind, before local biome
    /// scaling. Values stay in 0..1 (gusts/leaves/dust etc. are normalized intensities).
    pub const fn base_params(self) -> KindParams {
        match self {
            WeatherKind::Clear => KindParams::new(
                0.12, 0.0, 0.0, 0.0, 0.0, 0.15, 0.20, 0.0, 0.08, 0.30, 0.0, 1.2,
            ),
            WeatherKind::Fair => KindParams::new(
                0.40, 0.0, 0.0, 0.0, 0.0, 0.28, 0.35, 0.0, 0.15, 0.42, 0.0, 0.5,
            ),
            WeatherKind::Overcast => KindParams::new(
                0.82, 0.0, 0.0, 0.0, 0.0, 0.30, 0.35, 0.0, 0.10, 0.60, 0.0, -0.8,
            ),
            WeatherKind::Mist => KindParams::new(
                0.55, 0.0, 0.0, 0.0, 0.78, 0.10, 0.10, 0.0, 0.04, 0.88, 0.0, -1.0,
            ),
            WeatherKind::Drizzle => KindParams::new(
                0.80, 0.30, 0.0, 0.0, 0.12, 0.28, 0.30, 0.0, 0.08, 0.86, 0.0, -1.8,
            ),
            WeatherKind::Rain => KindParams::new(
                0.92, 0.72, 0.0, 0.05, 0.10, 0.46, 0.45, 0.0, 0.20, 0.95, 0.0, -3.2,
            ),
            WeatherKind::Thunderstorm => KindParams::new(
                1.0, 1.0, 0.0, 1.0, 0.16, 0.78, 0.90, 0.0, 0.45, 1.0, 1.0, -4.5,
            ),
            WeatherKind::Snow => KindParams::new(
                0.86, 0.0, 0.65, 0.0, 0.18, 0.38, 0.40, 0.0, 0.12, 0.82, 0.0, -2.2,
            ),
            WeatherKind::Blizzard => KindParams::new(
                1.0, 0.0, 1.0, 0.35, 0.40, 0.96, 1.0, 0.0, 0.30, 0.90, 0.0, -5.5,
            ),
            WeatherKind::DustStorm => KindParams::new(
                0.32, 0.0, 0.0, 0.0, 0.10, 0.74, 0.65, 0.88, 0.25, 0.12, 0.0, -0.5,
            ),
            WeatherKind::Gale => KindParams::new(
                0.62, 0.0, 0.0, 0.0, 0.04, 0.88, 0.95, 0.0, 0.85, 0.45, 0.0, -1.6,
            ),
        }
    }
}

/// Raw target parameters for a weather kind plus its temperature offset in °C.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KindParams {
    pub params: WeatherParams,
    pub temp_offset_c: f32,
}

impl KindParams {
    #[allow(clippy::too_many_arguments)]
    const fn new(
        cloud: f32,
        rain: f32,
        snow: f32,
        storm: f32,
        fog: f32,
        wind: f32,
        gusts: f32,
        dust: f32,
        leaves: f32,
        humidity: f32,
        lightning: f32,
        temp_offset_c: f32,
    ) -> Self {
        Self {
            params: WeatherParams {
                cloud,
                rain,
                snow,
                storm,
                fog,
                wind,
                gusts,
                dust,
                leaves,
                humidity,
                lightning,
            },
            temp_offset_c,
        }
    }
}

/// Continuous weather parameters. All fields except `humidity` are normalized 0..1
/// target intensities; `humidity` is also 0..1 relative humidity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WeatherParams {
    /// Cloud cover 0..1 (drives the live sky cumulus coverage).
    pub cloud: f32,
    /// Rain intensity 0..1.
    pub rain: f32,
    /// Snow intensity 0..1.
    pub snow: f32,
    /// Storm severity 0..1 (darkening, wind, lightning potential).
    pub storm: f32,
    /// Low mist/fog density 0..1.
    pub fog: f32,
    /// Normalized wind strength 0..1 (scaled to the world cloud/wind speed).
    pub wind: f32,
    /// Gustiness 0..1 (shader wave amp; sway rhythm).
    pub gusts: f32,
    /// Blowing dust density 0..1.
    pub dust: f32,
    /// Wind-blown leaves/petals presence 0..1.
    pub leaves: f32,
    /// Relative humidity 0..1.
    pub humidity: f32,
    /// Lightning potential 0..1 (thunderstorm charge).
    pub lightning: f32,
}

impl Default for WeatherParams {
    fn default() -> Self {
        Self::ZERO
    }
}

impl WeatherParams {
    pub const ZERO: Self = Self {
        cloud: 0.0,
        rain: 0.0,
        snow: 0.0,
        storm: 0.0,
        fog: 0.0,
        wind: 0.0,
        gusts: 0.0,
        dust: 0.0,
        leaves: 0.0,
        humidity: 0.0,
        lightning: 0.0,
    };

    /// Linear interpolation between two parameter sets (used to blend weather cells).
    pub fn lerp(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let l = |a: f32, b: f32| a + (b - a) * t;
        Self {
            cloud: l(self.cloud, other.cloud),
            rain: l(self.rain, other.rain),
            snow: l(self.snow, other.snow),
            storm: l(self.storm, other.storm),
            fog: l(self.fog, other.fog),
            wind: l(self.wind, other.wind),
            gusts: l(self.gusts, other.gusts),
            dust: l(self.dust, other.dust),
            leaves: l(self.leaves, other.leaves),
            humidity: l(self.humidity, other.humidity),
            lightning: l(self.lightning, other.lightning),
        }
    }

    /// Weighted sum `self + other * w` (bilinear weather-cell blending).
    pub fn add_scaled(self, other: Self, w: f32) -> Self {
        Self {
            cloud: self.cloud + other.cloud * w,
            rain: self.rain + other.rain * w,
            snow: self.snow + other.snow * w,
            storm: self.storm + other.storm * w,
            fog: self.fog + other.fog * w,
            wind: self.wind + other.wind * w,
            gusts: self.gusts + other.gusts * w,
            dust: self.dust + other.dust * w,
            leaves: self.leaves + other.leaves * w,
            humidity: self.humidity + other.humidity * w,
            lightning: self.lightning + other.lightning * w,
        }
    }

    /// Ease each field toward `target` with its own time constant (seconds). Clouds,
    /// storm and humidity are slow fronts; gusts and leaves react quickly.
    pub fn approach(self, target: Self, dt: f32) -> Self {
        let a = |cur: f32, tgt: f32, tau: f32| -> f32 {
            if dt <= 0.0 || tau <= 0.0 {
                return cur;
            }
            cur + (tgt - cur) * (1.0 - (-dt / tau).exp())
        };
        Self {
            cloud: a(self.cloud, target.cloud, 18.0),
            rain: a(self.rain, target.rain, 8.0),
            snow: a(self.snow, target.snow, 9.0),
            storm: a(self.storm, target.storm, 20.0),
            fog: a(self.fog, target.fog, 12.0),
            wind: a(self.wind, target.wind, 7.0),
            gusts: a(self.gusts, target.gusts, 4.0),
            dust: a(self.dust, target.dust, 10.0),
            leaves: a(self.leaves, target.leaves, 7.0),
            humidity: a(self.humidity, target.humidity, 20.0),
            lightning: a(self.lightning, target.lightning, 14.0),
        }
        .clamped()
    }

    /// Clamp every field to its valid 0..1 range.
    pub fn clamped(self) -> Self {
        let c = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        Self {
            cloud: c(self.cloud),
            rain: c(self.rain),
            snow: c(self.snow),
            storm: c(self.storm),
            fog: c(self.fog),
            wind: c(self.wind),
            gusts: c(self.gusts),
            dust: c(self.dust),
            leaves: c(self.leaves),
            humidity: c(self.humidity),
            lightning: c(self.lightning),
        }
    }

    /// Total precipitation intensity (rain + snow).
    #[inline]
    pub fn precip(self) -> f32 {
        self.rain + self.snow
    }
}

/// Time-of-day buckets used for weather probability bias.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Daypart {
    Dawn,
    Morning,
    Afternoon,
    Evening,
    Night,
}

impl Daypart {
    pub const COUNT: usize = 5;
    pub const ALL: [Daypart; Self::COUNT] = [
        Daypart::Dawn,
        Daypart::Morning,
        Daypart::Afternoon,
        Daypart::Evening,
        Daypart::Night,
    ];

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn name(self) -> &'static str {
        match self {
            Daypart::Dawn => "Dawn",
            Daypart::Morning => "Morning",
            Daypart::Afternoon => "Afternoon",
            Daypart::Evening => "Evening",
            Daypart::Night => "Night",
        }
    }

    /// Map the shared `SkyState::time_of_day` (0 = midnight, 0.25 = sunrise,
    /// 0.5 = noon, 0.75 = sunset) to a weather bias bucket.
    pub fn from_time_of_day(time_of_day: f32) -> Self {
        let t = time_of_day.rem_euclid(1.0);
        if !(0.20..0.82).contains(&t) {
            Daypart::Night
        } else if t < 0.32 {
            Daypart::Dawn
        } else if t < 0.55 {
            Daypart::Morning
        } else if t < 0.69 {
            Daypart::Afternoon
        } else {
            Daypart::Evening
        }
    }

    /// Probability multiplier for one weather kind at this time of day.
    pub fn kind_multiplier(self, kind: WeatherKind) -> f32 {
        DAYPART_MULT[kind.index()][self.index()]
    }
}

// Rows follow `WeatherKind::ALL`; columns follow `Daypart::ALL`.
const DAYPART_MULT: [[f32; Daypart::COUNT]; WeatherKind::COUNT] = [
    [0.90, 1.20, 0.85, 1.05, 1.10], // Clear
    [0.90, 1.15, 1.05, 1.20, 0.55], // Fair
    [1.00, 1.00, 1.00, 1.00, 1.00], // Overcast
    [2.40, 0.85, 0.35, 1.20, 1.45], // Mist
    [1.20, 1.10, 0.85, 1.00, 0.80], // Drizzle
    [1.00, 1.00, 1.05, 1.00, 0.85], // Rain
    [0.35, 0.75, 2.60, 0.90, 0.35], // Thunderstorm
    [1.00, 1.00, 0.95, 1.00, 1.05], // Snow
    [0.95, 0.95, 0.95, 1.00, 0.95], // Blizzard
    [0.30, 0.80, 2.00, 0.90, 0.15], // Dust Storm
    [0.65, 1.00, 1.25, 1.15, 0.70], // Gale
];

/// Per-biome weather character: weighted kind palette + local modifiers.
#[derive(Clone, Copy, Debug)]
pub struct BiomeWeatherProfile {
    /// Relative weights, indexed by [`WeatherKind::index`]. Nonzero total guaranteed.
    pub weights: [u16; WeatherKind::COUNT],
    /// °C added after the terrain climate field is mapped to temperature.
    pub temp_bias_c: f32,
    /// Typical diurnal temperature swing amplitude in °C (at clear sky).
    pub diurnal_swing_c: f32,
    /// Scales incoming precipitation (dry deserts evaporate most of it).
    pub precip_scale: f32,
    /// Scales incoming fog/mist.
    pub fog_scale: f32,
    /// Scales incoming wind.
    pub wind_scale: f32,
    /// Scales incoming blowing dust.
    pub dust_scale: f32,
    /// Scales incoming lightning potential.
    pub lightning_scale: f32,
    /// Additive relative-humidity bias.
    pub humidity_bias: f32,
    /// Probability that a weather cell rolls a new kind at an epoch boundary.
    pub change_chance: f32,
    /// How strongly the biome supports fireflies at dusk/night.
    pub firefly_affinity: f32,
}

impl BiomeWeatherProfile {
    /// Sum of the base weights (sanity/tests).
    pub fn weight_total(&self) -> u32 {
        self.weights.iter().map(|&w| w as u32).sum()
    }
}

/// Weather character of `biome` (hand-tuned; see tests for palette invariants).
pub const fn biome_weather_profile(biome: Biome) -> BiomeWeatherProfile {
    match biome {
        // Order: Clear, Fair, Overcast, Mist, Drizzle, Rain, Thunderstorm, Snow,
        //        Blizzard, DustStorm, Gale
        Biome::EmeraldMeadow => BiomeWeatherProfile {
            weights: [28, 27, 16, 5, 9, 9, 3, 1, 0, 0, 2],
            temp_bias_c: 0.5,
            diurnal_swing_c: 4.2,
            precip_scale: 1.00,
            fog_scale: 0.90,
            wind_scale: 1.00,
            dust_scale: 0.15,
            lightning_scale: 1.00,
            humidity_bias: 0.00,
            change_chance: 0.36,
            firefly_affinity: 1.00,
        },
        Biome::AutumnWoodland => BiomeWeatherProfile {
            weights: [30, 24, 18, 9, 7, 6, 2, 1, 0, 0, 3],
            temp_bias_c: -0.5,
            diurnal_swing_c: 4.5,
            precip_scale: 0.95,
            fog_scale: 1.05,
            wind_scale: 1.15,
            dust_scale: 0.15,
            lightning_scale: 0.70,
            humidity_bias: 0.02,
            change_chance: 0.39,
            firefly_affinity: 0.65,
        },
        Biome::BorealTaiga => BiomeWeatherProfile {
            weights: [22, 18, 20, 6, 6, 6, 1, 15, 0, 0, 6],
            temp_bias_c: -3.5,
            diurnal_swing_c: 3.8,
            precip_scale: 0.90,
            fog_scale: 1.00,
            wind_scale: 1.00,
            dust_scale: 0.05,
            lightning_scale: 0.50,
            humidity_bias: 0.03,
            change_chance: 0.33,
            firefly_affinity: 0.15,
        },
        Biome::SnowyAlpine => BiomeWeatherProfile {
            weights: [20, 12, 18, 5, 0, 2, 0, 24, 7, 0, 12],
            temp_bias_c: -8.5,
            diurnal_swing_c: 4.2,
            precip_scale: 1.05,
            fog_scale: 1.05,
            wind_scale: 1.25,
            dust_scale: 0.00,
            lightning_scale: 0.35,
            humidity_bias: 0.00,
            change_chance: 0.38,
            firefly_affinity: 0.00,
        },
        Biome::GloamfenMarsh => BiomeWeatherProfile {
            weights: [14, 16, 24, 21, 13, 7, 2, 1, 0, 0, 2],
            temp_bias_c: 0.5,
            diurnal_swing_c: 2.8,
            precip_scale: 1.10,
            fog_scale: 1.45,
            wind_scale: 0.80,
            dust_scale: 0.05,
            lightning_scale: 1.10,
            humidity_bias: 0.10,
            change_chance: 0.36,
            firefly_affinity: 1.35,
        },
        Biome::SunlitSavanna => BiomeWeatherProfile {
            weights: [36, 24, 10, 1, 4, 7, 8, 0, 0, 6, 4],
            temp_bias_c: 3.2,
            diurnal_swing_c: 6.0,
            precip_scale: 0.80,
            fog_scale: 0.55,
            wind_scale: 1.00,
            dust_scale: 0.55,
            lightning_scale: 1.15,
            humidity_bias: -0.08,
            change_chance: 0.36,
            firefly_affinity: 0.30,
        },
        Biome::SunbakedDesert => BiomeWeatherProfile {
            weights: [62, 20, 5, 0, 1, 1, 1, 0, 0, 8, 2],
            temp_bias_c: 4.5,
            diurnal_swing_c: 7.5,
            precip_scale: 0.22,
            fog_scale: 0.30,
            wind_scale: 1.05,
            dust_scale: 1.35,
            lightning_scale: 0.70,
            humidity_bias: -0.18,
            change_chance: 0.30,
            firefly_affinity: 0.00,
        },
        Biome::Rainforest => BiomeWeatherProfile {
            weights: [12, 18, 20, 6, 13, 20, 9, 0, 0, 0, 2],
            temp_bias_c: 2.6,
            diurnal_swing_c: 2.2,
            precip_scale: 1.20,
            fog_scale: 1.15,
            wind_scale: 0.85,
            dust_scale: 0.00,
            lightning_scale: 1.35,
            humidity_bias: 0.12,
            change_chance: 0.42,
            firefly_affinity: 0.80,
        },
        Biome::HighlandRock => BiomeWeatherProfile {
            weights: [26, 18, 18, 10, 3, 8, 3, 10, 0, 0, 4],
            temp_bias_c: -5.5,
            diurnal_swing_c: 4.2,
            precip_scale: 0.85,
            fog_scale: 1.00,
            wind_scale: 1.30,
            dust_scale: 0.10,
            lightning_scale: 0.60,
            humidity_bias: 0.00,
            change_chance: 0.40,
            firefly_affinity: 0.00,
        },
    }
}

/// Bilinear blend of the four weather cells around a world position, before local
/// biome/temperature resolution.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellBlend {
    /// Kind of the dominant (highest-weight) cell, for display; resolved targets are
    /// classified from the blended parameters instead.
    pub kind: WeatherKind,
    /// Bilinearly blended raw parameters of the four cells.
    pub params: WeatherParams,
    /// Bilinearly blended temperature offset (°C).
    pub temp_offset_c: f32,
}

/// Resolved local weather target: biome-scaled, temperature-aware and classified.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedTarget {
    pub kind: WeatherKind,
    pub params: WeatherParams,
    pub temperature_c: f32,
}

/// Deterministic `0..1` hash for one weather cell, epoch and salt.
#[inline]
fn cell_hash(seed: u64, cx: i32, cy: i32, epoch: u64, salt: u64) -> f32 {
    let e = (epoch & 0xFFFF_FFFF) as i32;
    let h = hash3(seed ^ 0x5745_4154_4845_5231, cx, cy, e);
    let v = mix64(h ^ salt.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    (v >> 40) as f32 * (1.0 / 16_777_216.0)
}

/// Weighted weather pick with the daypart bias applied.
pub fn pick_weighted(
    weights: &[u16; WeatherKind::COUNT],
    daypart: Daypart,
    roll: f32,
) -> WeatherKind {
    let mut total = 0.0f32;
    for (i, &w) in weights.iter().enumerate() {
        total += w as f32 * daypart.kind_multiplier(WeatherKind::from_index(i));
    }
    if total <= 0.0 {
        return WeatherKind::Fair;
    }
    let mut r = roll.clamp(0.0, 0.999_999) * total;
    let mut fallback = WeatherKind::Fair;
    for (i, &w) in weights.iter().enumerate() {
        let w = w as f32 * daypart.kind_multiplier(WeatherKind::from_index(i));
        if w > 0.0 {
            fallback = WeatherKind::from_index(i);
        }
        if r < w {
            return WeatherKind::from_index(i);
        }
        r -= w;
    }
    fallback
}

/// Kind of one weather cell at an epoch. A semimarkov persistence gate keeps the
/// previous epoch's kind until a seeded change roll passes (mean dwell
/// `1 / change_chance` epochs), so weather lingers for minutes instead of flickering.
pub fn cell_kind(
    seed: u64,
    cx: i32,
    cy: i32,
    epoch: u64,
    daypart: Daypart,
    biome: Biome,
) -> WeatherKind {
    let profile = biome_weather_profile(biome);
    let mut e = epoch;
    for _ in 0..64 {
        let change =
            e == 0 || cell_hash(seed, cx, cy, e, 0x4348_414E_4745_5F31) < profile.change_chance;
        if change {
            let roll = cell_hash(seed, cx, cy, e, 0x4B49_4E44_5F52_4F4C);
            return pick_weighted(&profile.weights, daypart, roll);
        }
        e -= 1;
    }
    // Practically unreachable (64 consecutive no-change gates); resolve deterministically.
    pick_weighted(
        &profile.weights,
        daypart,
        cell_hash(seed, cx, cy, 0, 0x4B49_4E44_5F52_4F4C),
    )
}

/// Centre world position of weather cell `(cx, cy)`.
#[inline]
pub fn cell_center(cx: i32, cy: i32) -> (f32, f32) {
    (
        (cx as f32 + 0.5) * WEATHER_CELL_PX,
        (cy as f32 + 0.5) * WEATHER_CELL_PX,
    )
}

/// The four weather cells around `(x, y)` with bilinear weights `[w00, w10, w01, w11]`.
pub fn cell_corners(x: f32, y: f32) -> ([(i32, i32); 4], [f32; 4]) {
    let gx = x / WEATHER_CELL_PX - 0.5;
    let gy = y / WEATHER_CELL_PX - 0.5;
    let ix = gx.floor();
    let iy = gy.floor();
    let fx = (gx - ix).clamp(0.0, 1.0);
    let fy = (gy - iy).clamp(0.0, 1.0);
    let cx = ix as i32;
    let cy = iy as i32;
    (
        [(cx, cy), (cx + 1, cy), (cx, cy + 1), (cx + 1, cy + 1)],
        [
            (1.0 - fx) * (1.0 - fy),
            fx * (1.0 - fy),
            (1.0 - fx) * fy,
            fx * fy,
        ],
    )
}

/// Sample and bilinearly blend the raw weather field at a world position.
/// `biome_at` is called with the world position of each cell centre (cache it per cell
/// when calling repeatedly: the smooth-terrain climate query is not free).
pub fn sample_cell_blend<F>(
    seed: u64,
    x: f32,
    y: f32,
    epoch: u64,
    daypart: Daypart,
    mut biome_at: F,
) -> CellBlend
where
    F: FnMut(f32, f32) -> Biome,
{
    let (corners, weights) = cell_corners(x, y);
    let mut params = WeatherParams::ZERO;
    let mut temp_offset = 0.0f32;
    let mut kind = WeatherKind::Fair;
    let mut best_w = -1.0f32;
    for (i, &(cx, cy)) in corners.iter().enumerate() {
        let w = weights[i];
        if w <= 0.0 {
            continue;
        }
        let (bx, by) = cell_center(cx, cy);
        let cell_biome = biome_at(bx, by);
        let k = cell_kind(seed, cx, cy, epoch, daypart, cell_biome);
        let kp = k.base_params();
        params = params.add_scaled(kp.params, w);
        temp_offset += kp.temp_offset_c * w;
        if w > best_w {
            best_w = w;
            kind = k;
        }
    }
    CellBlend {
        kind,
        params: params.clamped(),
        temp_offset_c: temp_offset,
    }
}

/// Classify continuous weather parameters back into a display/kind label.
pub fn classify_params(p: &WeatherParams) -> WeatherKind {
    if p.snow >= 0.18 {
        if p.snow >= 0.62 && p.wind >= 0.62 {
            WeatherKind::Blizzard
        } else {
            WeatherKind::Snow
        }
    } else if p.dust >= 0.25 {
        WeatherKind::DustStorm
    } else if p.storm >= 0.50 && p.rain >= 0.30 {
        WeatherKind::Thunderstorm
    } else if p.rain >= 0.55 {
        WeatherKind::Rain
    } else if p.rain >= 0.10 {
        WeatherKind::Drizzle
    } else if p.fog >= 0.42 {
        WeatherKind::Mist
    } else if p.leaves >= 0.55 || p.wind >= 0.68 {
        WeatherKind::Gale
    } else if p.cloud >= 0.68 {
        WeatherKind::Overcast
    } else if p.cloud >= 0.28 {
        WeatherKind::Fair
    } else {
        WeatherKind::Clear
    }
}

/// Diurnal temperature factor at `time_of_day` (1 at ~15:00, -1 at ~03:00).
#[inline]
pub fn diurnal_factor(time_of_day: f32) -> f32 {
    ((time_of_day.rem_euclid(1.0) - 0.625) * std::f32::consts::TAU).cos()
}

/// Resolve a blended cell sample against the local biome, climate temperature and
/// time of day. Applies local biome scaling, diurnal + weather temperature offsets and
/// rain/snow phase conversion around freezing.
pub fn resolve_natural_target(
    blend: &CellBlend,
    local_biome: Biome,
    temp_field: f32,
    time_of_day: f32,
) -> ResolvedTarget {
    let profile = biome_weather_profile(local_biome);
    let raw = blend.params.clamped();
    let cloud = raw.cloud;
    let wind = (raw.wind * profile.wind_scale).clamp(0.0, 1.0);
    let gusts = (raw.gusts * (0.75 + 0.25 * profile.wind_scale)).clamp(0.0, 1.0);
    let storm = (raw.storm * (0.75 + 0.25 * profile.wind_scale)).clamp(0.0, 1.0);
    let fog = (raw.fog * profile.fog_scale).clamp(0.0, 1.0);
    let dust = (raw.dust * profile.dust_scale).clamp(0.0, 1.0);
    let leaves = raw.leaves.clamp(0.0, 1.0);
    let lightning = (raw.lightning * profile.lightning_scale).clamp(0.0, 1.0);
    let humidity = (raw.humidity + profile.humidity_bias).clamp(0.0, 1.0);

    let swing = profile.diurnal_swing_c * (1.0 - 0.45 * cloud) * diurnal_factor(time_of_day);
    let temp_c = (-8.0
        + 38.0 * temp_field.clamp(0.0, 1.0)
        + profile.temp_bias_c
        + blend.temp_offset_c
        + swing)
        .clamp(-35.0, 50.0);

    // Total condensed precipitation, scaled by local climate (deserts evaporate most).
    let total = raw.precip() * profile.precip_scale;
    // Phase conversion around freezing: <=0.5 °C all snow, >=2.5 °C all rain.
    let snow_frac = ((2.5 - temp_c) / 2.0).clamp(0.0, 1.0);
    let params = WeatherParams {
        cloud,
        rain: total * (1.0 - snow_frac),
        snow: total * snow_frac,
        storm,
        fog,
        wind,
        gusts,
        dust,
        leaves,
        humidity,
        lightning,
    }
    .clamped();
    ResolvedTarget {
        kind: classify_params(&params),
        params,
        temperature_c: temp_c,
    }
}

/// Literal target for the debug preview override (`X` key): uses the kind's own
/// parameters without biome evaporation/phase filtering, only local temperature and
/// time-of-day for the HUD.
pub fn resolve_forced_target(
    kind: WeatherKind,
    local_biome: Biome,
    temp_field: f32,
    time_of_day: f32,
) -> ResolvedTarget {
    let profile = biome_weather_profile(local_biome);
    let kp = kind.base_params();
    let cloud = kp.params.cloud;
    let swing = profile.diurnal_swing_c * (1.0 - 0.45 * cloud) * diurnal_factor(time_of_day);
    let temperature_c =
        (-8.0 + 38.0 * temp_field.clamp(0.0, 1.0) + profile.temp_bias_c + kp.temp_offset_c + swing)
            .clamp(-35.0, 50.0);
    ResolvedTarget {
        kind,
        params: kp.params.clamped(),
        temperature_c,
    }
}

/// Lightning flash/bolt envelope and deterministic storm scheduler state.
#[derive(Clone, Debug, PartialEq)]
pub struct LightningState {
    pub active: bool,
    /// Seconds since the current strike started.
    pub t: f32,
    pub duration: f32,
    pub pulses: u8,
    /// Current flash envelope 0..[`LIGHTNING_FLASH_MAX`].
    pub flash: f32,
    /// Current bolt visibility 0..1.
    pub bolt: f32,
    /// Horizontal bolt position across the view, 0..1.
    pub bolt_x: f32,
    /// Seed for the procedural bolt geometry.
    pub bolt_seed: u32,
    /// Seconds until the next eligible strike.
    pub next_in: f32,
    /// Number of strikes started (salt for deterministic choices).
    pub serial: u64,
    /// Total strikes started in this state's lifetime.
    pub strikes: u32,
}

impl LightningState {
    fn for_seed(_seed: u64) -> Self {
        Self {
            active: false,
            t: 0.0,
            duration: 0.0,
            pulses: 1,
            flash: 0.0,
            bolt: 0.0,
            bolt_x: 0.5,
            bolt_seed: 0,
            next_in: 5.0,
            serial: 0,
            strikes: 0,
        }
    }
}

/// Deterministic random value for a lightning strike decision.
#[inline]
fn strike_rand(seed: u64, serial: u64, salt: u64) -> f32 {
    let s = (serial & 0xFFFF_FFFF) as i32;
    let h = hash3(
        seed ^ 0x4C49_4748_544E_494E,
        s,
        (salt & 0xFFFF_FFFF) as i32,
        (salt >> 32) as i32,
    );
    (mix64(h) >> 40) as f32 * (1.0 / 16_777_216.0)
}

fn pulse_env(t: f32, start: f32, attack: f32, decay: f32) -> f32 {
    let u = t - start;
    if u <= 0.0 || u >= attack + decay {
        return 0.0;
    }
    if u < attack {
        u / attack
    } else {
        let k = 1.0 - (u - attack) / decay;
        k * k
    }
}

/// Lightning flash + bolt visibility envelopes at time `t` after a strike start.
pub fn lightning_envelope(t: f32, pulses: u8) -> (f32, f32) {
    if pulses >= 2 {
        let first = pulse_env(t, 0.0, 0.03, 0.08);
        let second = pulse_env(t, 0.13, 0.03, 0.18) * 0.88;
        let flash = first.max(second);
        let bolt_first = if t < 0.10 {
            (1.0 - t / 0.10).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let bolt_second = if (0.13..0.22).contains(&t) {
            (1.0 - (t - 0.13) / 0.09) * 0.85
        } else {
            0.0
        };
        (flash, bolt_first.max(bolt_second))
    } else {
        let flash = pulse_env(t, 0.0, 0.03, 0.20);
        let bolt = if t < 0.11 {
            (1.0 - t / 0.11).clamp(0.0, 1.0)
        } else {
            0.0
        };
        (flash, bolt)
    }
}

/// Complete live weather state (plain data: `Clone + PartialEq` is the save snapshot).
#[derive(Clone, Debug, PartialEq)]
pub struct WeatherState {
    pub seed: u64,
    /// Continuous weather clock in seconds (advances even while the day cycle is paused).
    pub clock: f32,
    /// Current weather epoch index (`floor(clock / WEATHER_EPOCH_SECS)`).
    pub epoch: u64,
    /// Daypart captured at the start of the current epoch (keeps cell choices stable).
    /// The adapter supplies it at every rollover via [`WeatherState::step_with_daypart`];
    /// plain [`WeatherState::step`] keeps the existing value. Copy it verbatim when saving.
    pub epoch_daypart: Daypart,
    /// Display kind of the active target (resolved target's classified kind).
    pub target_kind: WeatherKind,
    /// Smoothed current parameters (what rendering, HUD and gameplay read).
    pub params: WeatherParams,
    /// Target parameters the state is easing toward.
    pub target_params: WeatherParams,
    /// Smoothed current temperature in °C.
    pub temperature_c: f32,
    /// Target temperature in °C.
    pub target_temperature_c: f32,
    /// Ground wetness 0..1 (rain soak minus evaporation/sun/wind drying).
    pub wetness: f32,
    /// Snow cover on the ground 0..1.
    pub snow_cover: f32,
    /// Lightning scheduler + current flash/bolt envelopes.
    pub lightning: LightningState,
}

impl WeatherState {
    /// Neutral initial state (a fair day); call [`WeatherState::snap_to_target`] once a
    /// real local target is sampled so the first rendered frame already matches it.
    pub fn new(seed: u64) -> Self {
        let fair = WeatherKind::Fair.base_params().params;
        Self {
            seed,
            clock: 0.0,
            epoch: 0,
            epoch_daypart: Daypart::Morning,
            target_kind: WeatherKind::Fair,
            params: fair,
            target_params: fair,
            temperature_c: 15.0,
            target_temperature_c: 15.0,
            wetness: 0.0,
            snow_cover: 0.0,
            lightning: LightningState::for_seed(seed),
        }
    }

    /// Epoch index for a weather-clock time.
    #[inline]
    pub fn epoch_at(clock: f32) -> u64 {
        (clock.max(0.0) / WEATHER_EPOCH_SECS).floor() as u64
    }

    /// Jump directly to a resolved target (boot, seed change, debug force): params,
    /// temperature and target kind snap; accumulated wetness/snow are preserved.
    pub fn snap_to_target(&mut self, target: &ResolvedTarget) {
        self.params = target.params.clamped();
        self.target_params = target.params.clamped();
        self.temperature_c = target.temperature_c;
        self.target_temperature_c = target.temperature_c;
        self.target_kind = target.kind;
    }

    /// Reseed for a new world (fresh weather clock, ground and lightning).
    pub fn reset_for_seed(&mut self, seed: u64) {
        *self = Self::new(seed);
    }

    /// Advance by `dt` seconds toward `target`, keeping the stored daypart across epoch
    /// rollovers. Use [`WeatherState::step_with_daypart`] when a day/night clock is coupled.
    pub fn step(&mut self, dt: f32, target: &ResolvedTarget) {
        let daypart = self.epoch_daypart;
        self.step_with_daypart(dt, target, daypart);
    }

    /// Advance by `dt` seconds toward `target`. When the weather clock crosses an epoch
    /// boundary, `daypart_now` (the coupled day/night clock's current daypart) is captured
    /// into `epoch_daypart`, so a saved state stays internally consistent.
    pub fn step_with_daypart(&mut self, dt: f32, target: &ResolvedTarget, daypart_now: Daypart) {
        if !dt.is_finite() || dt <= 0.0 {
            self.target_kind = target.kind;
            self.target_params = target.params.clamped();
            self.target_temperature_c = target.temperature_c;
            return;
        }
        let dt = dt.min(MAX_STEP_SECS);
        self.clock += dt;
        let epoch = Self::epoch_at(self.clock);
        if epoch != self.epoch {
            self.epoch = epoch;
            self.epoch_daypart = daypart_now;
        }

        let tgt = target.params.clamped();
        self.params = self.params.approach(tgt, dt);
        self.target_params = tgt;
        self.target_temperature_c = target.temperature_c;
        // Temperature follows fronts and the 300 s day cycle; 22 s keeps most of the
        // diurnal swing while softening sudden weather changes.
        let temp_a = 1.0 - (-dt / 22.0).exp();
        self.temperature_c += (target.temperature_c - self.temperature_c) * temp_a;
        self.temperature_c = self.temperature_c.clamp(-40.0, 55.0);
        self.target_kind = target.kind;

        self.step_ground(dt);
        self.step_lightning(dt);
    }

    fn step_ground(&mut self, dt: f32) {
        let rain = self.params.rain.clamp(0.0, 1.0);
        let snow = self.params.snow.clamp(0.0, 1.0);
        let temp = self.temperature_c;

        // Rain soak: heavy rain saturates in ~12–15 s, drizzle slowly dampens.
        if rain > 0.005 {
            let soak = 0.105 * rain.powf(0.85) * (1.0 - self.wetness * 0.55);
            self.wetness += soak * dt;
        }
        // Drying: strongest in clear warm sun, weak on cold overcast nights.
        let sun = (1.0 - self.params.cloud.clamp(0.0, 1.0)).clamp(0.0, 1.0);
        let warmth = ((temp + 6.0) / 30.0).clamp(0.25, 1.4);
        let dry = (0.004 + 0.014 * sun + 0.004 * self.params.wind.clamp(0.0, 1.0)) * warmth;
        self.wetness -= dry * dt * (0.3 + 0.7 * self.wetness.clamp(0.0, 1.0));
        self.wetness = self.wetness.clamp(0.0, 1.0);

        // Snow accumulates only below freezing and melts in warmth or rain.
        if snow > 0.01 && temp <= 1.5 {
            let freeze = ((1.5 - temp) / 1.5).clamp(0.25, 1.0);
            self.snow_cover +=
                0.045 * snow * freeze * (1.0 - 0.55 * self.snow_cover.clamp(0.0, 1.0)) * dt;
        }
        if self.snow_cover > 0.0 {
            let melt_warm = (temp - 0.5).max(0.0) * 0.011;
            let melt_rain = rain * 0.060;
            let melt = (melt_warm + melt_rain) * dt;
            if melt > 0.0 {
                let before = self.snow_cover;
                self.snow_cover -= melt * (0.25 + 0.75 * self.snow_cover.clamp(0.0, 1.0));
                let melted = (before - self.snow_cover).max(0.0);
                self.wetness = (self.wetness + melted * 0.25).clamp(0.0, 1.0);
            }
        }
        self.snow_cover = self.snow_cover.clamp(0.0, 1.0);
        if self.snow_cover < 0.002 && snow <= 0.01 {
            self.snow_cover = 0.0;
        }
    }

    fn step_lightning(&mut self, dt: f32) {
        let charge = (self.params.storm.clamp(0.0, 1.0) * self.params.lightning.clamp(0.0, 1.0))
            .clamp(0.0, 1.0);
        if self.lightning.active {
            self.lightning.t += dt;
            if self.lightning.t >= self.lightning.duration {
                self.lightning.active = false;
                self.lightning.flash = 0.0;
                self.lightning.bolt = 0.0;
            } else {
                let (f, b) = lightning_envelope(self.lightning.t, self.lightning.pulses);
                let strength = 0.55 + 0.45 * charge;
                self.lightning.flash =
                    (f * LIGHTNING_FLASH_MAX * strength).min(LIGHTNING_FLASH_MAX);
                self.lightning.bolt = b.clamp(0.0, 1.0);
            }
            return;
        }
        self.lightning.flash = 0.0;
        self.lightning.bolt = 0.0;
        if charge > 0.24 {
            self.lightning.next_in -= dt;
            if self.lightning.next_in <= 0.0 {
                self.start_strike(charge);
            }
        } else {
            // Calm weather: keep the countdown near the usual first-strike window.
            self.lightning.next_in = self.lightning.next_in.clamp(2.5, 9.0);
        }
    }

    fn start_strike(&mut self, charge: f32) {
        self.lightning.serial = self.lightning.serial.wrapping_add(1);
        let s = self.lightning.serial;
        let r_pulses = strike_rand(self.seed, s, 1);
        let r_x = strike_rand(self.seed, s, 2);
        let r_seed = strike_rand(self.seed, s, 3);
        let r_wait = strike_rand(self.seed, s, 4);
        let pulses = if r_pulses < 0.32 { 2 } else { 1 };
        self.lightning.active = true;
        self.lightning.t = 0.0;
        self.lightning.pulses = pulses;
        self.lightning.duration = if pulses >= 2 { 0.42 } else { 0.28 };
        self.lightning.bolt_x = 0.22 + 0.56 * r_x;
        self.lightning.bolt_seed = (r_seed * 4_294_967_295.0) as u32;
        self.lightning.flash = 0.0;
        self.lightning.bolt = 0.0;
        self.lightning.strikes = self.lightning.strikes.saturating_add(1);
        self.lightning.next_in =
            ((4.5 + 8.5 * r_wait) / (0.55 + 0.85 * charge)).max(LIGHTNING_MIN_GAP_SECS);
    }

    /// Weather suitability for fireflies: damp, mild, calm air is best; rain, snow,
    /// storms, hard wind and thick fog suppress them.
    pub fn firefly_factor(&self) -> f32 {
        let dry_ok = 1.0
            - (self.params.rain * 2.5
                + self.params.snow * 2.2
                + self.params.storm * 1.8
                + self.params.dust * 2.0)
                .clamp(0.0, 1.0);
        let wind_ok = 1.0 - (self.params.wind - 0.35).max(0.0) * 1.6;
        let fog_ok = 1.0 - (self.params.fog - 0.65).max(0.0) * 1.3;
        let t = ((self.temperature_c - 8.0) / 6.0).clamp(0.0, 1.0);
        let temp_on = t * t * (3.0 - 2.0 * t);
        let damp = 0.65 + 0.35 * self.wetness.clamp(0.0, 1.0);
        (dry_ok * wind_ok.clamp(0.0, 1.0) * fog_ok.clamp(0.0, 1.0) * temp_on * damp).clamp(0.0, 1.0)
    }

    /// How readily something would burn right now (0 wet/snowed, 1 tinder dry). No
    /// fire system exists in the open world yet; this is the clean hook for later.
    pub fn flammability(&self) -> f32 {
        ((1.0 - self.wetness.clamp(0.0, 1.0)) * (1.0 - self.snow_cover.clamp(0.0, 1.0)))
            .clamp(0.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_biome_cells(x: f32, y: f32) -> Biome {
        // Coarse synthetic biome layout for pure tests: cold north, hot south, wet east.
        if y < -3000.0 {
            Biome::SnowyAlpine
        } else if x > 2500.0 {
            Biome::Rainforest
        } else if y > 3000.0 {
            Biome::SunbakedDesert
        } else {
            Biome::EmeraldMeadow
        }
    }

    #[test]
    fn profiles_are_valid_and_cover_all_nine_biomes() {
        for biome in Biome::ALL {
            let p = biome_weather_profile(biome);
            assert_eq!(
                p.weight_total(),
                100,
                "{} weights should sum to 100",
                biome.name()
            );
            assert!(p.precip_scale > 0.0 && p.wind_scale > 0.0 && p.fog_scale > 0.0);
            let nonzero = p.weights.iter().filter(|&&w| w > 0).count();
            assert!(nonzero >= 5, "{} needs a varied palette", biome.name());
            assert!((0.0..=1.0).contains(&p.change_chance));
        }
        // Cold biomes own snow; hot/dry biomes never pick it naturally.
        let alpine = biome_weather_profile(Biome::SnowyAlpine);
        assert!(
            alpine.weights[WeatherKind::Snow.index()]
                + alpine.weights[WeatherKind::Blizzard.index()]
                >= 28
        );
        for warm in [
            Biome::SunbakedDesert,
            Biome::SunlitSavanna,
            Biome::Rainforest,
        ] {
            let p = biome_weather_profile(warm);
            assert_eq!(p.weights[WeatherKind::Snow.index()], 0, "{}", warm.name());
            assert_eq!(
                p.weights[WeatherKind::Blizzard.index()],
                0,
                "{}",
                warm.name()
            );
        }
        let marsh = biome_weather_profile(Biome::GloamfenMarsh);
        assert!(
            marsh.weights[WeatherKind::Snow.index()] <= 1,
            "marsh snow is a rare cold snap"
        );
        let rainforest = biome_weather_profile(Biome::Rainforest);
        let rain_total = rainforest.weights[WeatherKind::Drizzle.index()]
            + rainforest.weights[WeatherKind::Rain.index()]
            + rainforest.weights[WeatherKind::Thunderstorm.index()];
        assert!(rain_total >= 40, "rainforest should be rainy");
        let desert = biome_weather_profile(Biome::SunbakedDesert);
        assert!(desert.weights[WeatherKind::DustStorm.index()] >= 8);
    }

    #[test]
    fn cell_kinds_are_deterministic_and_seed_sensitive() {
        let a = cell_kind(7, 3, -2, 11, Daypart::Afternoon, Biome::EmeraldMeadow);
        let b = cell_kind(7, 3, -2, 11, Daypart::Afternoon, Biome::EmeraldMeadow);
        assert_eq!(a, b);
        let mut seen = std::collections::HashSet::new();
        for seed in 0..20 {
            seen.insert(cell_kind(
                seed,
                3,
                -2,
                11,
                Daypart::Afternoon,
                Biome::Rainforest,
            ));
        }
        assert!(
            seen.len() >= 3,
            "rainforest should show several kinds across seeds"
        );
    }

    #[test]
    fn cell_selection_frequencies_follow_daypart_and_biome_bias() {
        // Sweep many independent cells/epochs and compare frequencies with the tables.
        let mut counts = [[0u32; WeatherKind::COUNT]; Biome::COUNT];
        let samples = 4000u32;
        for s in 0..samples {
            let cx = (s % 67) as i32 - 33;
            let cy = (s / 67) as i32 - 30;
            let epoch = 3 + (s % 5) as u64;
            for biome in Biome::ALL {
                let k = cell_kind(101 + s as u64 * 13, cx, cy, epoch, Daypart::Morning, biome);
                counts[biome.index()][k.index()] += 1;
            }
        }
        // Rainforest rain+thunder should dominate; desert clear should dominate.
        let rf = &counts[Biome::Rainforest.index()];
        let rf_wet = rf[WeatherKind::Drizzle.index()]
            + rf[WeatherKind::Rain.index()]
            + rf[WeatherKind::Thunderstorm.index()];
        assert!(
            rf_wet * 100 / samples >= 35,
            "rainforest wet share {rf_wet}/{samples}"
        );
        let ds = &counts[Biome::SunbakedDesert.index()];
        assert!(
            ds[WeatherKind::Clear.index()] * 100 / samples >= 30,
            "desert clear share {}",
            ds[WeatherKind::Clear.index()]
        );
        assert!(ds[WeatherKind::DustStorm.index()] > ds[WeatherKind::Snow.index()]);
        let al = &counts[Biome::SnowyAlpine.index()];
        let al_snow = al[WeatherKind::Snow.index()] + al[WeatherKind::Blizzard.index()];
        assert!(
            al_snow * 100 / samples >= 25,
            "alpine snow share {al_snow}/{samples}"
        );

        // Daypart coupling: marsh dawn mist vs afternoon mist; rainforest afternoon storms vs night.
        let mut dawn_mist = 0u32;
        let mut noon_mist = 0u32;
        let mut afternoon_storm = 0u32;
        let mut night_storm = 0u32;
        for s in 0..2000u32 {
            let e = 2 + (s % 7) as u64;
            let cx = (s % 41) as i32 - 20;
            let cy = (s / 41) as i32 - 24;
            let d = cell_kind(5 + s as u64, cx, cy, e, Daypart::Dawn, Biome::GloamfenMarsh);
            let a = cell_kind(
                5 + s as u64,
                cx,
                cy,
                e,
                Daypart::Afternoon,
                Biome::GloamfenMarsh,
            );
            if d == WeatherKind::Mist {
                dawn_mist += 1;
            }
            if a == WeatherKind::Mist {
                noon_mist += 1;
            }
            let ra = cell_kind(
                9 + s as u64,
                cx,
                cy,
                e,
                Daypart::Afternoon,
                Biome::Rainforest,
            );
            let rn = cell_kind(9 + s as u64, cx, cy, e, Daypart::Night, Biome::Rainforest);
            if ra == WeatherKind::Thunderstorm {
                afternoon_storm += 1;
            }
            if rn == WeatherKind::Thunderstorm {
                night_storm += 1;
            }
        }
        assert!(
            dawn_mist > noon_mist * 2,
            "dawn mist {dawn_mist} vs afternoon {noon_mist}"
        );
        assert!(
            afternoon_storm > night_storm * 2,
            "afternoon storm {afternoon_storm} vs night {night_storm}"
        );
    }

    #[test]
    fn persistence_gate_gives_multi_epoch_dwell_runs() {
        // Over a long epoch sequence in a stable biome, count how often a cell changes kind.
        let mut changes = 0u32;
        let mut prev = cell_kind(42, 1, 2, 0, Daypart::Morning, Biome::EmeraldMeadow);
        for e in 1..400u64 {
            let k = cell_kind(42, 1, 2, e, Daypart::Morning, Biome::EmeraldMeadow);
            if k != prev {
                changes += 1;
            }
            prev = k;
        }
        assert!(
            changes > 20 && changes < 200,
            "change count {changes}/399 outside plausible dwell range"
        );
    }

    #[test]
    fn cell_blend_is_continuous_across_cell_borders() {
        let x = WEATHER_CELL_PX;
        let c = WEATHER_CELL_PX * 0.5;
        let eps = 0.01f32;
        let a = sample_cell_blend(7, x - eps, c, 4, Daypart::Morning, test_biome_cells);
        let b = sample_cell_blend(7, x + eps, c, 4, Daypart::Morning, test_biome_cells);
        for (pa, pb) in [
            (a.params.cloud, b.params.cloud),
            (a.params.rain, b.params.rain),
            (a.params.snow, b.params.snow),
            (a.params.fog, b.params.fog),
            (a.params.wind, b.params.wind),
            (a.params.dust, b.params.dust),
            (a.temp_offset_c, b.temp_offset_c),
        ] {
            assert!(
                (pa - pb).abs() < 0.03,
                "cell border discontinuity {pa} vs {pb}"
            );
        }
        // A point far from a border must be dominated by its own cell.
        let center = sample_cell_blend(7, c, c, 4, Daypart::Morning, test_biome_cells);
        let direct = cell_kind(7, 0, 0, 4, Daypart::Morning, test_biome_cells(c, c));
        assert_eq!(center.kind, direct);
    }

    #[test]
    fn bilinear_weights_sum_to_one_and_center_on_cell_centers() {
        let c = WEATHER_CELL_PX * 0.5;
        for (x, y) in [
            (0.0, 0.0),
            (c, c),
            (-WEATHER_CELL_PX, 3333.3),
            (WEATHER_CELL_PX - 0.1, -0.1),
        ] {
            let (_, w) = cell_corners(x, y);
            assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-5);
            assert!(w.iter().all(|&v| v >= -1e-6 && v <= 1.0 + 1e-6));
        }
        let (cells, w) = cell_corners(c, c);
        assert_eq!(cells[0], (0, 0));
        assert!((w[0] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn desert_evaporates_rain_and_cold_alpine_turns_rain_to_snow() {
        let rain = CellBlend {
            kind: WeatherKind::Rain,
            params: WeatherKind::Rain.base_params().params,
            temp_offset_c: -3.2,
        };
        let desert = resolve_natural_target(&rain, Biome::SunbakedDesert, 0.85, 0.5);
        let rainforest = resolve_natural_target(&rain, Biome::Rainforest, 0.85, 0.5);
        assert!(
            rainforest.params.rain > desert.params.rain * 3.0,
            "desert rain should evaporate"
        );
        assert!(desert.temperature_c > 20.0);
        // Alpine at a cold climate field: rain becomes snow, and the label follows phase.
        let alpine = resolve_natural_target(&rain, Biome::SnowyAlpine, 0.1, 0.5);
        assert!(
            alpine.params.snow > 0.4,
            "alpine rain should freeze into snow"
        );
        assert_eq!(alpine.params.rain, 0.0);
        assert_ne!(alpine.kind, WeatherKind::Rain);
    }

    #[test]
    fn temperature_is_warmest_mid_afternoon_and_biomes_differ() {
        assert!(diurnal_factor(0.625) > 0.999);
        assert!(diurnal_factor(0.125) < -0.999);
        let clear = CellBlend {
            kind: WeatherKind::Clear,
            params: WeatherKind::Clear.base_params().params,
            temp_offset_c: 1.2,
        };
        let desert_noon = resolve_natural_target(&clear, Biome::SunbakedDesert, 0.8, 0.625);
        let desert_night = resolve_natural_target(&clear, Biome::SunbakedDesert, 0.8, 0.125);
        assert!(desert_noon.temperature_c - desert_night.temperature_c > 12.0);
        let alpine_noon = resolve_natural_target(&clear, Biome::SnowyAlpine, 0.2, 0.625);
        assert!(alpine_noon.temperature_c < desert_noon.temperature_c - 15.0);
    }

    #[test]
    fn state_eases_to_target_without_overshoot() {
        let start = resolve_forced_target(WeatherKind::Clear, Biome::EmeraldMeadow, 0.5, 0.5);
        let storm =
            resolve_forced_target(WeatherKind::Thunderstorm, Biome::EmeraldMeadow, 0.5, 0.5);
        let mut st = WeatherState::new(7);
        st.snap_to_target(&start);
        assert!(st.params.rain < 0.01);
        for _ in 0..300 {
            st.step(0.1, &storm);
            assert!(st.params.rain <= storm.params.rain + 1e-5);
            assert!(st.params.rain >= -1e-6);
            assert!(st.params.cloud <= 1.0 && st.params.storm <= 1.0);
        }
        assert!(
            st.params.rain > 0.7,
            "rain should approach target, got {}",
            st.params.rain
        );
        assert!(st.params.cloud > 0.8, "cloud {}", st.params.cloud);
        assert!((st.params.rain - storm.params.rain).abs() < 0.3);
        assert_eq!(st.target_kind, WeatherKind::Thunderstorm);
    }

    #[test]
    fn state_is_frame_rate_independent_enough_for_weather_transitions() {
        let start = resolve_forced_target(WeatherKind::Clear, Biome::EmeraldMeadow, 0.5, 0.5);
        let rain = resolve_forced_target(WeatherKind::Rain, Biome::EmeraldMeadow, 0.5, 0.5);
        let mut a = WeatherState::new(1);
        let mut b = WeatherState::new(1);
        a.snap_to_target(&start);
        b.snap_to_target(&start);
        for _ in 0..600 {
            a.step(1.0 / 60.0, &rain);
        }
        for _ in 0..100 {
            b.step(0.1, &rain);
        }
        // Same simulated 10 s (within MAX_STEP_SECS 0.25); exponential approach agrees closely.
        assert!((a.params.rain - b.params.rain).abs() < 0.02);
        assert!((a.temperature_c - b.temperature_c).abs() < 0.5);
    }

    #[test]
    fn rain_soaks_ground_and_clear_weather_dries_it() {
        let rain = resolve_forced_target(WeatherKind::Rain, Biome::EmeraldMeadow, 0.5, 0.5);
        let clear = resolve_forced_target(WeatherKind::Clear, Biome::SunbakedDesert, 0.8, 0.625);
        let mut st = WeatherState::new(3);
        st.snap_to_target(&rain);
        for _ in 0..200 {
            st.step(0.2, &rain);
        } // 40 s
        assert!(
            st.wetness > 0.85,
            "heavy rain should soak ground, got {}",
            st.wetness
        );
        assert!(st.snow_cover <= 0.001);
        let wet_after_rain = st.wetness;
        st.step(0.1, &clear);
        for _ in 0..450 {
            st.step(0.2, &clear);
        } // 90 s of warming desert sun
        assert!(
            st.wetness < wet_after_rain * 0.75,
            "ground should dry in the sun: {wet_after_rain} -> {} (rain {}, cloud {}, temp {}, snow {})",
            st.wetness,
            st.params.rain,
            st.params.cloud,
            st.temperature_c,
            st.snow_cover
        );
        assert!(st.params.rain < 0.05);
        assert!(st.params.snow < 0.01);
    }

    #[test]
    fn snow_accumulates_below_freezing_and_melts_in_warmth() {
        let snow = resolve_forced_target(WeatherKind::Snow, Biome::SnowyAlpine, 0.15, 0.5);
        let clear_warm =
            resolve_forced_target(WeatherKind::Clear, Biome::SunbakedDesert, 0.8, 0.625);
        let mut st = WeatherState::new(4);
        st.snap_to_target(&snow);
        assert!(
            st.temperature_c < 0.0,
            "alpine snow temp {}",
            st.temperature_c
        );
        for _ in 0..150 {
            st.step(0.2, &snow);
        } // 30 s
        assert!(
            st.snow_cover > 0.45,
            "snow should settle, got {}",
            st.snow_cover
        );
        assert!(st.params.snow > 0.5);
        let cover = st.snow_cover;
        for _ in 0..300 {
            st.step(0.2, &clear_warm);
        } // 60 s warm desert
        assert!(
            st.snow_cover < cover * 0.35,
            "snow should melt in desert heat, got {}",
            st.snow_cover
        );
        assert!(st.temperature_c > 20.0);
    }

    #[test]
    fn rain_clears_snow_cover_fast() {
        let snow = resolve_forced_target(WeatherKind::Snow, Biome::SnowyAlpine, 0.15, 0.5);
        let mut st = WeatherState::new(4);
        st.snap_to_target(&snow);
        for _ in 0..150 {
            st.step(0.2, &snow);
        }
        let cover = st.snow_cover;
        let rain_warm = resolve_forced_target(WeatherKind::Rain, Biome::EmeraldMeadow, 0.5, 0.5);
        // Warm the state and force target rain; rain phase only happens above freezing.
        st.temperature_c = 9.0;
        for _ in 0..100 {
            let mut t = rain_warm;
            t.temperature_c = 9.0;
            st.step(0.2, &t);
        }
        assert!(
            st.snow_cover < cover * 0.4,
            "rain should wash snow away, got {}",
            st.snow_cover
        );
    }

    #[test]
    fn lightning_only_fires_in_storms_with_capped_flash_and_gaps() {
        let calm = resolve_forced_target(WeatherKind::Clear, Biome::EmeraldMeadow, 0.5, 0.5);
        let storm =
            resolve_forced_target(WeatherKind::Thunderstorm, Biome::EmeraldMeadow, 0.5, 0.5);
        let mut st = WeatherState::new(11);
        st.snap_to_target(&calm);
        for _ in 0..600 {
            st.step(0.1, &calm);
        }
        assert_eq!(
            st.lightning.strikes, 0,
            "clear weather must not produce lightning"
        );

        let mut st = WeatherState::new(11);
        st.snap_to_target(&storm);
        let mut peak = 0.0f32;
        let mut starts = 0u32;
        let mut was_active = false;
        let mut active_since: Option<f32> = None;
        let mut gaps = Vec::new();
        for i in 0..1200 {
            st.step(0.05, &storm);
            peak = peak.max(st.lightning.flash);
            if st.lightning.active && !was_active {
                starts += 1;
                let t = i as f32 * 0.05;
                if let Some(prev) = active_since {
                    gaps.push(t - prev);
                }
                active_since = Some(t);
            }
            was_active = st.lightning.active;
            assert!(st.lightning.flash <= LIGHTNING_FLASH_MAX + 1e-5);
            assert!((0.0..=1.0).contains(&st.lightning.flash));
            assert!((0.0..=1.0).contains(&st.lightning.bolt));
        }
        assert!(
            starts >= 2,
            "a full minute of thunderstorm should strike at least twice"
        );
        assert!(
            peak <= LIGHTNING_FLASH_MAX + 1e-5 && peak > 0.15,
            "peak flash {peak}"
        );
        for gap in &gaps {
            assert!(
                *gap >= LIGHTNING_MIN_GAP_SECS - 0.05,
                "lightning gap too short: {gaps:?}"
            );
        }
    }

    #[test]
    fn lightning_is_deterministic_for_same_seed_and_steps() {
        let storm =
            resolve_forced_target(WeatherKind::Thunderstorm, Biome::EmeraldMeadow, 0.5, 0.5);
        let mut a = WeatherState::new(77);
        let mut b = WeatherState::new(77);
        a.snap_to_target(&storm);
        b.snap_to_target(&storm);
        for _ in 0..400 {
            a.step(0.1, &storm);
            b.step(0.1, &storm);
        }
        assert_eq!(a, b);
        assert!(a.lightning.serial > 0);
    }

    #[test]
    fn snapshot_clone_restores_exact_state() {
        let storm =
            resolve_forced_target(WeatherKind::Thunderstorm, Biome::GloamfenMarsh, 0.6, 0.7);
        let mut st = WeatherState::new(9);
        st.snap_to_target(&storm);
        for _ in 0..73 {
            st.step(0.07, &storm);
        }
        let saved = st.clone();
        let mut restored = saved.clone();
        for _ in 0..50 {
            st.step(0.1, &storm);
            restored.step(0.1, &storm);
        }
        assert_eq!(st, restored);
        assert_eq!(saved.epoch_daypart, Daypart::Morning);
    }

    #[test]
    fn daypart_buckets_cover_the_clock() {
        assert_eq!(Daypart::from_time_of_day(0.199), Daypart::Night);
        assert_eq!(Daypart::from_time_of_day(0.20), Daypart::Dawn);
        assert_eq!(Daypart::from_time_of_day(0.319), Daypart::Dawn);
        assert_eq!(Daypart::from_time_of_day(0.32), Daypart::Morning);
        assert_eq!(Daypart::from_time_of_day(0.549), Daypart::Morning);
        assert_eq!(Daypart::from_time_of_day(0.55), Daypart::Afternoon);
        assert_eq!(Daypart::from_time_of_day(0.689), Daypart::Afternoon);
        assert_eq!(Daypart::from_time_of_day(0.69), Daypart::Evening);
        assert_eq!(Daypart::from_time_of_day(0.819), Daypart::Evening);
        assert_eq!(Daypart::from_time_of_day(0.82), Daypart::Night);
        assert_eq!(Daypart::from_time_of_day(0.0), Daypart::Night);
        assert_eq!(Daypart::from_time_of_day(0.25), Daypart::Dawn);
        assert_eq!(Daypart::from_time_of_day(0.5), Daypart::Morning);
        assert_eq!(Daypart::from_time_of_day(0.6), Daypart::Afternoon);
        assert_eq!(Daypart::from_time_of_day(0.75), Daypart::Evening);
        assert_eq!(Daypart::from_time_of_day(0.95), Daypart::Night);
        let mut prev = Daypart::from_time_of_day(-0.01);
        for i in 1..=200 {
            let d = Daypart::from_time_of_day(i as f32 / 200.0);
            let _ = prev;
            prev = d;
        }
        assert_eq!(prev, Daypart::from_time_of_day(1.0));
    }

    #[test]
    fn step_with_daypart_captures_rollover_and_reset_clears_ledgers() {
        let fair = resolve_forced_target(WeatherKind::Fair, Biome::EmeraldMeadow, 0.5, 0.5);
        let mut st = WeatherState::new(5);
        st.snap_to_target(&fair);
        st.wetness = 0.7;
        st.snow_cover = 0.4;
        st.clock = WEATHER_EPOCH_SECS - 0.05;
        assert_eq!(st.epoch, 0);
        st.step_with_daypart(0.2, &fair, Daypart::Night);
        assert_eq!(st.epoch, 1, "clock crossed the epoch boundary");
        assert_eq!(
            st.epoch_daypart,
            Daypart::Night,
            "rollover captures the coupled daypart"
        );
        // Plain step keeps the stored daypart when another epoch rolls.
        st.clock = WEATHER_EPOCH_SECS * 2.0 - 0.05;
        st.step(0.2, &fair);
        assert_eq!(st.epoch, 2);
        assert_eq!(st.epoch_daypart, Daypart::Night);
        // A new seed clears the weather clock and the ground aftermath.
        st.reset_for_seed(99);
        assert_eq!(st.seed, 99);
        assert_eq!(st.clock, 0.0);
        assert_eq!(st.epoch, 0);
        assert_eq!(st.wetness, 0.0);
        assert_eq!(st.snow_cover, 0.0);
        assert_eq!(st.lightning.strikes, 0);
    }

    #[test]
    fn firefly_factor_suppresses_wet_windy_stormy_weather() {
        let clear = resolve_forced_target(WeatherKind::Clear, Biome::GloamfenMarsh, 0.75, 0.9);
        let storm =
            resolve_forced_target(WeatherKind::Thunderstorm, Biome::GloamfenMarsh, 0.5, 0.9);
        let mut a = WeatherState::new(1);
        let mut b = WeatherState::new(1);
        a.snap_to_target(&clear);
        a.wetness = 0.8;
        a.temperature_c = 20.0;
        b.snap_to_target(&storm);
        b.temperature_c = 20.0;
        assert!(a.firefly_factor() > 0.8);
        assert!(b.firefly_factor() < 0.1);
        assert!(WeatherState::new(1).flammability() == 1.0);
        a.snow_cover = 0.5;
        assert!(a.flammability() < 0.25);
    }

    #[test]
    fn classification_matches_representative_params() {
        for kind in WeatherKind::ALL {
            let p = kind.base_params().params;
            let got = classify_params(&p);
            if kind == WeatherKind::Overcast {
                // Overcast's low wind/leaves do not read as Gale etc.; it stays Overcast.
                assert_eq!(got, kind, "{kind:?} classified as {got:?}");
            } else if kind == WeatherKind::Blizzard {
                assert_eq!(got, WeatherKind::Blizzard);
            } else {
                assert_eq!(got, kind, "{kind:?} classified as {got:?}");
            }
        }
    }
}
