// GNU GPL v3 only. See WEBVIEW2-EXCEPTION.txt for the section 7 permission.

use crate::{push_to_talk::Binding, shortcut};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
};

pub const DEFAULT_INPUT: &str = "input:default";
pub const MAX_PROFILES: usize = 32;
pub const MAX_PROFILE_NAME: usize = 48;
const MAX_OUTPUT_RULES: usize = 256;
const DISCORD: &str = "app:discord.exe";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub active: usize,
    pub profiles: Vec<Profile>,
    #[serde(default)]
    pub output_switching: bool,
    #[serde(default)]
    pub output_rules: Vec<OutputRule>,
    pub close_to_tray: bool,
    pub minimize_to_tray: bool,
    pub start_minimized: bool,
    pub hotkey: bool,
    #[serde(default = "shortcut::default_key")]
    pub toggle_key: Binding,
    #[serde(default = "default_toggle_sounds")]
    pub toggle_sounds: bool,
    #[serde(default = "default_sound_volume")]
    pub sound_volume: u8,
    #[serde(default)]
    pub sound_style: SoundStyle,
    #[serde(default)]
    pub custom_sounds: CustomSounds,
    #[serde(default)]
    pub light_theme: bool,
    #[serde(default)]
    pub accent: Accent,
    #[serde(default)]
    pub show_indicator: bool,
    #[serde(default)]
    pub indicator_events: IndicatorEvents,
    #[serde(default)]
    pub indicator: IndicatorStyle,
    #[serde(default)]
    pub updates: UpdateMode,
}

// The existing showIndicator switch remains the master opt-in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct IndicatorEvents {
    pub activity: bool,
    pub hotkey: bool,
    pub output: bool,
}

impl Default for IndicatorEvents {
    fn default() -> Self {
        Self {
            activity: true,
            hotkey: true,
            output: true,
        }
    }
}

impl IndicatorEvents {
    pub fn any(self) -> bool {
        self.activity || self.hotkey || self.output
    }
}

/// Global desktop preferences. Coordinates are percentages of the free
/// space after the indicator and its edge inset have been accounted for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct IndicatorStyle {
    pub confirmation_ms: u16,
    pub icon: bool,
    pub title: bool,
    pub source: bool,
    pub amount: bool,
    pub bar: bool,
    pub primary: bool,
    pub scale: u8,
    pub opacity: u8,
    pub background: u8,
    pub x: u8,
    pub y: u8,
    pub inset: u8,
}

impl Default for IndicatorStyle {
    fn default() -> Self {
        Self {
            confirmation_ms: 2000,
            icon: true,
            title: true,
            source: true,
            amount: true,
            bar: true,
            primary: false,
            scale: 80,
            opacity: 90,
            background: 65,
            x: 100,
            y: 100,
            inset: 16,
        }
    }
}

impl IndicatorStyle {
    pub fn normalized(mut self) -> Self {
        if !self.title && !self.source && !self.amount && !self.bar {
            self.icon = true;
        }
        self.scale = self.scale.clamp(50, 160);
        self.confirmation_ms = self.confirmation_ms.clamp(500, 10_000);
        self.opacity = self.opacity.clamp(10, 100);
        self.background = self.background.min(100);
        self.x = self.x.min(100);
        self.y = self.y.min(100);
        self.inset = self.inset.min(100);
        self
    }
}

// Rules stay on this PC. Only the endpoint ID identifies a device. The name
// lets Settings show a saved choice even while the device is disconnected.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutputRule {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<OutputRole>,
    pub enabled: bool,
    pub profile: Option<usize>,
}

// Roles are user assignments. Matching still uses the Windows endpoint ID
// and the saved action, even if Windows reports a misleading device type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutputRole {
    Speakers,
    Headset,
}

#[derive(Clone, Copy, PartialEq)]
pub struct OutputAction {
    pub enabled: bool,
    pub profile: Option<usize>,
}

fn default_toggle_sounds() -> bool {
    true
}

fn default_sound_volume() -> u8 {
    100
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    #[default]
    Gold,
    Mint,
    Blue,
    Violet,
    Rose,
}

impl Accent {
    // The on-screen indicator always uses a dark background.
    pub fn rgb(self) -> [u8; 3] {
        match self {
            Self::Gold => [0xff, 0xcd, 0x4c],
            Self::Mint => [0x5c, 0xe2, 0xb5],
            Self::Blue => [0x78, 0xbb, 0xff],
            Self::Violet => [0xbc, 0xa2, 0xff],
            Self::Rose => [0xff, 0x92, 0xb3],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SoundStyle {
    #[default]
    Glass,
    Spark,
    Switch,
    Drop,
    Original,
    Custom,
}

// These paths are desktop preferences. They never travel with a Profile.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomSounds {
    pub on: Option<PathBuf>,
    pub off: Option<PathBuf>,
}

impl CustomSounds {
    pub fn path(&self, enabled: bool) -> Option<&Path> {
        if enabled {
            self.on.as_deref()
        } else {
            self.off.as_deref()
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateMode {
    Manual,
    #[default]
    Check,
    Download,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub name: String,
    pub mode: Mode,
    #[serde(default)]
    pub push_to_talk: Option<Binding>,
    pub triggers: Vec<Trigger>,
    pub targets: Vec<Target>,
    pub exclusions: Vec<Source>,
    pub reduction: u32,
    pub attack_ms: u32,
    pub hold_ms: u32,
    pub release_ms: u32,
    pub curve: Curve,
    pub confirm_ms: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    All,
    Selected,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Curve {
    Smooth,
    Linear,
    Fast,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Trigger {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    #[serde(default)]
    pub direct_input: bool,
    // Profiles saved before isolation was available keep the regular meter.
    #[serde(default)]
    pub isolate_app: bool,
    pub threshold_db: i32,
    pub gain_db: i32,
    pub smoothing_ms: u32,
    pub reduction: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub min: u32,
    pub max: u32,
    pub threshold_db: i32,
}

impl Default for Settings {
    fn default() -> Self {
        let trigger = |id: &str, name: &str| Trigger {
            id: id.into(),
            name: name.into(),
            enabled: true,
            direct_input: false,
            isolate_app: id == DISCORD,
            threshold_db: -38,
            gain_db: 0,
            smoothing_ms: 30,
            reduction: None,
        };
        Self {
            active: 0,
            output_switching: false,
            output_rules: Vec::new(),
            close_to_tray: true,
            minimize_to_tray: false,
            start_minimized: false,
            hotkey: true,
            toggle_key: shortcut::default_key(),
            toggle_sounds: default_toggle_sounds(),
            sound_volume: default_sound_volume(),
            sound_style: SoundStyle::default(),
            custom_sounds: CustomSounds::default(),
            light_theme: false,
            accent: Accent::default(),
            show_indicator: false,
            indicator_events: IndicatorEvents::default(),
            indicator: IndicatorStyle::default(),
            updates: UpdateMode::default(),
            profiles: vec![Profile {
                name: "Default".into(),
                mode: Mode::All,
                push_to_talk: None,
                triggers: vec![
                    trigger(DISCORD, "Discord.exe"),
                    trigger(DEFAULT_INPUT, "Default communications mic"),
                ],
                targets: vec![],
                exclusions: vec![],
                reduction: 80,
                attack_ms: 100,
                hold_ms: 500,
                release_ms: 750,
                curve: Curve::Smooth,
                confirm_ms: 40,
            }],
        }
    }
}

fn invalid(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

fn valid_text(s: &str) -> bool {
    !s.trim().is_empty() && !s.contains(char::is_control)
}

fn validate_sources<'a>(ids: impl Iterator<Item = &'a str>, allow_input: bool) -> io::Result<()> {
    let mut seen = HashSet::new();
    for id in ids {
        let valid = id == "system"
            || (allow_input && id.strip_prefix("input:").is_some_and(valid_text))
            || id.strip_prefix("app:").is_some_and(|s| {
                valid_text(s) && !s.contains(['/', '\\']) && s == s.to_lowercase()
            });
        if !valid || !seen.insert(id) {
            return Err(invalid(
                "Missing, invalid or duplicate audio source. Use lowercase app IDs.",
            ));
        }
    }
    Ok(())
}

impl Profile {
    pub fn validate(&self) -> io::Result<()> {
        if let Some(binding) = self.push_to_talk {
            binding.validate().map_err(invalid)?;
        }
        if !valid_text(&self.name) || self.name.chars().count() > MAX_PROFILE_NAME {
            return Err(invalid("Profile names must contain 1 to 48 characters."));
        }
        if self.reduction > 100
            || self.attack_ms > 2000
            || self.hold_ms > 5000
            || self.release_ms > 5000
            || self.confirm_ms > 5000
        {
            return Err(invalid("Reduction or timing is out of range."));
        }
        validate_sources(self.triggers.iter().map(|t| t.id.as_str()), true)?;
        validate_sources(self.targets.iter().map(|t| t.id.as_str()), false)?;
        validate_sources(self.exclusions.iter().map(|s| s.id.as_str()), false)?;
        for t in &self.triggers {
            if !(-80..=0).contains(&t.threshold_db)
                || !(-20..=20).contains(&t.gain_db)
                || t.smoothing_ms > 500
                || t.reduction.is_some_and(|r| r > 100)
            {
                return Err(invalid("Trigger sensitivity or reduction is out of range."));
            }
        }
        for t in &self.targets {
            if t.min > t.max || t.max > 100 || !(-80..=0).contains(&t.threshold_db) {
                return Err(invalid("Target limits or threshold are out of range."));
            }
        }
        Ok(())
    }
}

impl Settings {
    // Friendly names may be identical, or change after a device reconnects.
    pub fn output_action(&self, id: &str) -> Option<OutputAction> {
        if !self.output_switching {
            return None;
        }
        self.output_rules
            .iter()
            .find(|rule| rule.id == id)
            .map(|rule| OutputAction {
                enabled: rule.enabled,
                profile: rule.profile,
            })
    }

    pub fn profile(&self) -> &Profile {
        &self.profiles[self.active]
    }

    pub fn validate(&self) -> io::Result<()> {
        if self.profiles.len() > MAX_PROFILES || self.active >= self.profiles.len() {
            return Err(invalid("Select a valid profile (up to 32 profiles)."));
        }
        if self.sound_volume > 100 {
            return Err(invalid("Set shortcut sound volume between 0% and 100%."));
        }
        if !self.indicator_events.any() {
            return Err(invalid(
                "Choose at least one event for the on-screen indicator.",
            ));
        }
        if self.indicator != self.indicator.normalized() {
            return Err(invalid(
                "Keep at least one indicator detail and check the duration, size, opacity and position.",
            ));
        }
        if self.output_rules.len() > MAX_OUTPUT_RULES {
            return Err(invalid(
                "Too many saved output devices. Remove an unused rule.",
            ));
        }
        let mut devices = HashSet::new();
        let mut roles = HashSet::new();
        for rule in &self.output_rules {
            if !rule.id.strip_prefix("output:").is_some_and(valid_text)
                || rule.id.chars().count() > 1024
                || !valid_text(&rule.name)
                || rule.name.chars().count() > 512
                || !devices.insert(rule.id.as_str())
            {
                return Err(invalid("Invalid or duplicate output device."));
            }
            if let Some(role) = rule.role
                && !roles.insert(role)
            {
                return Err(invalid("Choose only one output for each device role."));
            }
            if let Some(index) = rule.profile
                && (!rule.enabled || index >= self.profiles.len())
            {
                return Err(invalid(
                    "Select a valid profile for the output device or pause ducking.",
                ));
            }
        }
        shortcut::hotkey(self.toggle_key).map_err(invalid)?;
        for profile in &self.profiles {
            profile.validate()?;
            if self.hotkey && profile.push_to_talk == Some(self.toggle_key) {
                return Err(invalid(&format!(
                    "The ducking shortcut is used for push to talk in “{}”. Choose a different shortcut.",
                    profile.name
                )));
            }
        }
        Ok(())
    }

    pub fn load(dir: &Path) -> io::Result<Self> {
        let bytes = match fs::read(dir.join("settings.json")) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        let mut settings: Self =
            serde_json::from_slice(&bytes).map_err(|e| invalid(&e.to_string()))?;
        // A hand-edited display setting should not stop audio control.
        settings.indicator = settings.indicator.normalized();
        settings.sound_volume = settings.sound_volume.min(100);
        if !settings.indicator_events.any() {
            settings.show_indicator = false;
            settings.indicator_events = IndicatorEvents::default();
        }
        settings.validate()?;
        Ok(settings)
    }

    pub fn save(&self, dir: &Path) -> io::Result<()> {
        self.validate()?;
        fs::create_dir_all(dir)?;
        let temp = dir.join(format!("settings.{}.tmp", std::process::id()));
        let mut saved = serde_json::to_value(self)?;
        saved["savedVersion"] = env!("CARGO_PKG_VERSION").into();
        fs::write(&temp, serde_json::to_vec_pretty(&saved)?)?;
        fs::rename(temp, dir.join("settings.json"))
    }
}

pub fn state_dir() -> io::Result<PathBuf> {
    if let Some(path) = std::env::var_os("CDUCK_DATA_DIR").filter(|p| !p.is_empty()) {
        return Ok(path.into());
    }
    Ok(PathBuf::from(
        std::env::var_os("APPDATA")
            .ok_or_else(|| invalid("Windows AppData folder unavailable."))?,
    )
    .join("cDuck"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_indicator_toggle_survives_and_style_can_be_saved_independently() {
        let mut legacy = serde_json::to_value(Settings::default()).unwrap();
        legacy["showIndicator"] = true.into();
        legacy.as_object_mut().unwrap().remove("indicator");
        legacy.as_object_mut().unwrap().remove("indicatorEvents");
        let mut settings: Settings = serde_json::from_value(legacy).unwrap();
        assert!(settings.show_indicator);
        assert_eq!(settings.indicator_events, IndicatorEvents::default());
        settings.indicator_events.activity = false;
        settings.indicator_events.output = false;
        assert_eq!(settings.indicator, IndicatorStyle::default());
        settings.indicator = serde_json::from_str(
            r#"{"opacity":25,"background":0,"icon":false,"primary":true,"x":15}"#,
        )
        .unwrap();
        assert!(settings.indicator.source);
        assert_eq!(settings.indicator.y, 100);
        settings.show_indicator = false;
        assert!(settings.validate().is_ok());
        let bytes = serde_json::to_vec(&settings).unwrap();
        assert_eq!(
            serde_json::from_slice::<Settings>(&bytes).unwrap(),
            settings
        );
    }

    #[test]
    fn normalize_out_of_range_or_empty_indicator() {
        let bad = IndicatorStyle {
            confirmation_ms: 30,
            icon: false,
            title: false,
            source: false,
            amount: false,
            bar: false,
            opacity: 0,
            background: 255,
            scale: 20,
            x: 240,
            y: 150,
            inset: 101,
            primary: true,
        };
        let good = bad.normalized();
        assert_eq!(good.confirmation_ms, 500);
        assert!(good.icon && !good.source && !good.title && !good.amount && !good.bar);
        assert_eq!((good.opacity, good.background, good.scale), (10, 100, 50));
        assert_eq!((good.x, good.y, good.inset), (100, 100, 100));
        assert_eq!(good.normalized(), good);
        assert!(
            Settings {
                indicator: bad,
                ..Settings::default()
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn appearance_is_optional_for_older_settings_and_kept_across_restarts() {
        let mut legacy = serde_json::to_value(Settings::default()).unwrap();
        legacy.as_object_mut().unwrap().remove("accent");
        legacy.as_object_mut().unwrap().remove("showIndicator");
        let mut settings: Settings = serde_json::from_value(legacy).unwrap();
        assert_eq!(settings.accent, Accent::Gold);
        assert!(!settings.show_indicator);
        settings.show_indicator = true;
        settings.light_theme = true;
        for color in [
            Accent::Gold,
            Accent::Mint,
            Accent::Blue,
            Accent::Violet,
            Accent::Rose,
        ] {
            settings.accent = color;
            let saved = serde_json::to_value(&settings).unwrap();
            assert_eq!(saved["showIndicator"], true);
            assert_eq!(serde_json::from_value::<Settings>(saved).unwrap(), settings);
        }
    }

    #[test]
    fn output_rules_are_opt_in_and_identify_devices_by_id() {
        let defaults = Settings::default();
        assert!(!defaults.output_switching);
        assert!(defaults.output_rules.is_empty());
        let mut legacy = serde_json::to_value(&defaults).unwrap();
        legacy.as_object_mut().unwrap().remove("outputSwitching");
        legacy.as_object_mut().unwrap().remove("outputRules");
        let mut settings: Settings = serde_json::from_value(legacy).unwrap();
        assert_eq!(settings, defaults);
        for (id, enabled, profile) in [("a", false, None), ("b", true, None), ("c", true, Some(0))]
        {
            settings.output_rules.push(OutputRule {
                id: format!("output:{id}"),
                name: "USB Audio".into(),
                role: None,
                enabled,
                profile,
            });
        }
        settings.validate().unwrap();
        let duplicate = settings.output_rules[0].clone();
        settings.output_rules.push(duplicate);
        assert!(settings.validate().is_err());
    }

    #[test]
    fn legacy_output_rules_have_no_role_and_manual_roles_are_unique() {
        let legacy = serde_json::json!({
            "id":"output:a", "name":"Headset", "enabled":false, "profile":null
        });
        let speakers: OutputRule = serde_json::from_value(legacy.clone()).unwrap();
        assert_eq!(speakers.role, None);
        assert_eq!(serde_json::to_value(&speakers).unwrap(), legacy);

        let headset = OutputRule {
            id: "output:b".into(),
            enabled: true,
            ..speakers.clone()
        };
        let mut settings = Settings {
            output_rules: vec![speakers, headset],
            ..Settings::default()
        };
        for role in [OutputRole::Headset, OutputRole::Speakers] {
            settings.output_rules[0].role = Some(role);
            settings.output_rules[1].role = Some(role);
            assert!(settings.validate().is_err());
        }
        settings.output_rules[0].role = Some(OutputRole::Speakers);
        settings.output_rules[1].role = Some(OutputRole::Headset);
        settings.validate().unwrap();
        let mut saved = serde_json::to_value(&settings).unwrap();
        assert_eq!(saved["outputRules"][0]["role"], "speakers");
        assert_eq!(saved["outputRules"][1]["role"], "headset");
        saved["outputRules"][0]["role"] = "unknown".into();
        assert!(serde_json::from_value::<Settings>(saved).is_err());
    }

    #[test]
    fn invalid_output_rules_are_rejected() {
        let mut settings = Settings::default();
        let mut rule = serde_json::json!({
            "id": "output:headset", "name": "Headset", "enabled": true, "profile": 0
        });
        for (field, value) in [
            ("id", "input:headset".into()),
            ("id", "output: ".into()),
            ("name", " ".into()),
            ("name", "a\nb".into()),
            ("profile", 1.into()),
            ("enabled", false.into()),
        ] {
            let mut bad = rule.clone();
            bad[field] = value;
            settings.output_rules = vec![serde_json::from_value(bad).unwrap()];
            assert!(settings.validate().is_err());
        }
        rule["extra"] = true.into();
        assert!(serde_json::from_value::<OutputRule>(rule).is_err());
    }

    #[test]
    fn older_settings_keep_dark_mode_and_light_mode_round_trips() {
        let mut saved = serde_json::to_value(Settings::default()).unwrap();
        saved.as_object_mut().unwrap().remove("lightTheme");
        let mut settings: Settings = serde_json::from_value(saved).unwrap();
        assert!(!settings.light_theme);
        settings.light_theme = true;
        let saved = serde_json::to_value(&settings).unwrap();
        assert_eq!(saved["lightTheme"], true);
        assert_eq!(serde_json::from_value::<Settings>(saved).unwrap(), settings);
    }

    #[test]
    fn new_profiles_isolate_discord_and_preserve_a_saved_opt_out() {
        let mut settings = Settings::default();
        let triggers = &mut settings.profiles[0].triggers;
        assert_eq!(triggers[0].id, "app:discord.exe");
        assert!(triggers[0].isolate_app);
        assert!(!triggers[1].isolate_app);
        triggers[0].isolate_app = false;
        let saved = serde_json::to_value(&settings).unwrap();
        assert_eq!(saved["profiles"][0]["triggers"][0]["isolateApp"], false);
        assert_eq!(serde_json::from_value::<Settings>(saved).unwrap(), settings);
    }

    #[test]
    fn older_settings_default_to_checks_and_remember_the_update_mode() {
        let mut value = serde_json::to_value(Settings::default()).unwrap();
        value.as_object_mut().unwrap().remove("updates");
        let mut settings: Settings = serde_json::from_value(value).unwrap();
        assert_eq!(settings.updates, UpdateMode::Check);
        for mode in [UpdateMode::Manual, UpdateMode::Download] {
            settings.updates = mode;
            let bytes = serde_json::to_vec(&settings).unwrap();
            assert_eq!(
                serde_json::from_slice::<Settings>(&bytes).unwrap().updates,
                mode
            );
        }
    }

    #[test]
    fn older_profiles_keep_the_regular_meter_until_isolation_is_enabled() {
        let mut saved = serde_json::to_value(Settings::default()).unwrap();
        for t in saved["profiles"][0]["triggers"].as_array_mut().unwrap() {
            t.as_object_mut().unwrap().remove("isolateApp");
        }
        let mut settings: Settings = serde_json::from_value(saved).unwrap();
        assert!(!settings.profile().triggers[0].isolate_app);
        settings.profiles[0].triggers[0].isolate_app = true;
        let value = serde_json::to_value(&settings).unwrap();
        assert_eq!(value["profiles"][0]["triggers"][0]["isolateApp"], true);
        assert_eq!(value["profiles"][0]["triggers"][1]["isolateApp"], false);
        assert_eq!(serde_json::from_value::<Settings>(value).unwrap(), settings);
    }

    #[test]
    fn existing_mics_stay_passive_until_explicitly_enabled() {
        let mut saved = serde_json::to_value(Settings::default()).unwrap();
        for t in saved["profiles"][0]["triggers"].as_array_mut().unwrap() {
            t.as_object_mut().unwrap().remove("directInput");
        }
        let mut settings: Settings = serde_json::from_value(saved).unwrap();
        assert!(!settings.profile().triggers[1].direct_input);
        settings.profiles[0].triggers[1].direct_input = true;
        let bytes = serde_json::to_vec(&settings).unwrap();
        assert_eq!(
            serde_json::from_slice::<Settings>(&bytes).unwrap(),
            settings
        );
    }

    #[test]
    fn legacy_profiles_have_no_binding_and_new_bindings_are_per_profile() {
        let mut legacy = serde_json::to_value(Settings::default()).unwrap();
        legacy["profiles"][0]
            .as_object_mut()
            .unwrap()
            .remove("pushToTalk");
        let mut settings: Settings = serde_json::from_value(legacy).unwrap();
        assert_eq!(settings.profile().push_to_talk, None);
        let mut second = settings.profile().clone();
        second.name = "Push to talk".into();
        second.push_to_talk = Some(Binding {
            key: 5,
            ctrl: false,
            shift: false,
            alt: false,
        });
        settings.profiles.push(second);
        settings.validate().unwrap();
        let bytes = serde_json::to_vec(&settings).unwrap();
        assert_eq!(
            serde_json::from_slice::<Settings>(&bytes).unwrap(),
            settings
        );
        settings.profiles[1].push_to_talk.as_mut().unwrap().key = 0;
        assert!(settings.validate().is_err());
    }

    #[test]
    fn older_settings_keep_their_shortcut_switch_and_gain_sound() {
        let mut legacy = serde_json::to_value(Settings::default()).unwrap();
        legacy.as_object_mut().unwrap().remove("toggleKey");
        legacy.as_object_mut().unwrap().remove("toggleSounds");
        legacy.as_object_mut().unwrap().remove("soundStyle");
        for enabled in [true, false] {
            legacy["hotkey"] = enabled.into();
            let settings: Settings = serde_json::from_value(legacy.clone()).unwrap();
            assert_eq!(settings.hotkey, enabled);
            assert_eq!(settings.toggle_key, shortcut::default_key());
            assert!(settings.toggle_sounds);
            assert_eq!(settings.sound_style, SoundStyle::Glass);
            settings.validate().unwrap();
        }
    }

    #[test]
    fn sound_style_defaults_to_glass_and_upgrades_preserve_mute_and_key() {
        let defaults = Settings::default();
        assert_eq!(defaults.sound_style, SoundStyle::Glass);
        let mut legacy = serde_json::to_value(&defaults).unwrap();
        legacy.as_object_mut().unwrap().remove("soundStyle");
        legacy.as_object_mut().unwrap().remove("customSounds");
        legacy.as_object_mut().unwrap().remove("soundVolume");
        legacy["toggleSounds"] = false.into();
        legacy["toggleKey"]["key"] = b'K'.into();
        let upgraded: Settings = serde_json::from_value(legacy).unwrap();
        assert_eq!(upgraded.sound_style, SoundStyle::Glass);
        assert_eq!(upgraded.custom_sounds, CustomSounds::default());
        assert_eq!(upgraded.sound_volume, 100);
        assert!(!upgraded.toggle_sounds);
        assert_eq!(upgraded.toggle_key.key, b'K');
        for style in ["glass", "spark", "switch", "drop", "original", "custom"] {
            let mut updated = serde_json::to_value(&upgraded).unwrap();
            updated["customSounds"]["on"] = r"C:\Sounds\Chime ①.mp3".into();
            updated["customSounds"]["off"] = r"C:\Sounds\Chime ②.ogg".into();
            updated["soundStyle"] = style.into();
            let saved: Settings = serde_json::from_value(updated.clone()).unwrap();
            assert_eq!(serde_json::to_value(saved).unwrap(), updated);
        }
    }

    #[test]
    fn only_the_enabled_toggle_key_is_reserved_across_profiles() {
        let mut settings = Settings::default();
        let mut other = settings.profile().clone();
        other.name = "Streaming".into();
        other.push_to_talk = Some(shortcut::default_key());
        settings.profiles.push(other);
        assert!(
            settings
                .validate()
                .unwrap_err()
                .to_string()
                .contains("Streaming")
        );
        settings.hotkey = false;
        settings.validate().unwrap();
        settings.toggle_key = Binding {
            key: 120,
            ctrl: false,
            shift: false,
            alt: false,
        };
        settings.hotkey = true;
        settings.validate().unwrap();
        settings.profiles[0].push_to_talk = Some(settings.toggle_key);
        assert!(settings.validate().is_err());
    }

    #[test]
    fn settings_survive_restart_and_invalid_changes_cannot_overwrite_them() {
        let path = std::env::temp_dir().join(format!("cduck-profiles-test-{}", std::process::id()));
        let mut settings = Settings::default();
        assert_eq!(settings.profile().reduction, 80);
        settings.save(&path).unwrap();
        settings.profiles.push(settings.profile().clone());
        settings.active = 1;
        settings.profiles[1].name = "Game".into();
        settings.profiles[1].reduction = 60;
        settings.toggle_key.key = b'M';
        settings.toggle_sounds = false;
        settings.sound_volume = 46;
        settings.indicator.confirmation_ms = 7400;
        settings.sound_style = SoundStyle::Switch;
        settings.custom_sounds.on = Some(r"C:\Sounds\soft.wav".into());
        settings.output_switching = true;
        settings.output_rules = vec![
            OutputRule {
                id: "output:speakers".into(),
                name: "Speakers".into(),
                role: Some(OutputRole::Speakers),
                enabled: false,
                profile: None,
            },
            OutputRule {
                id: "output:headset".into(),
                name: "Headset".into(),
                role: Some(OutputRole::Headset),
                enabled: true,
                profile: Some(1),
            },
        ];
        settings.save(&path).unwrap();
        let loaded = Settings::load(&path).unwrap();
        assert_eq!(loaded, settings);
        settings.profiles[1].reduction = 101;
        assert!(settings.save(&path).is_err());
        assert_eq!(Settings::load(&path).unwrap(), loaded);
        fs::remove_file(path.join("settings.json")).unwrap();
        fs::remove_dir(path).unwrap();
    }

    #[test]
    fn invalid_profile_or_duplicate_source_is_rejected() {
        let mut settings = Settings::default();
        let duplicate = settings.profile().triggers[0].clone();
        settings.profiles[0].triggers.push(duplicate);
        assert!(settings.validate().is_err());
        settings.profiles.clear();
        assert!(settings.validate().is_err());
    }
}
