use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CursorShape {
    #[default]
    Block,
    Beam,
    Underline,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub shell: Option<String>,
    pub directory: Option<PathBuf>,
    pub tab_name: Option<String>,
    pub color_scheme: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ColorScheme {
    pub ansi: [String; 16],
    pub cursor: Option<String>,
    pub selection: Option<String>,
}

pub const SYNTAX_LABELS: [&str; 8] = [
    "Commands",
    "Built-in commands",
    "Options and flags",
    "Strings",
    "Variables",
    "File paths",
    "Syntax errors",
    "Autosuggestions",
];

pub const SYNTAX_PRESETS: [(&str, [&str; 8]); 5] = [
    (
        "Veyl Default",
        [
            "#98C379", "#FFAB91", "#80CBC4", "#A3D977", "#E5A35C", "#61AFEF", "#E06C75", "#8A8A8A",
        ],
    ),
    (
        "One Dark",
        [
            "#98C379", "#E5C07B", "#56B6C2", "#98C379", "#D19A66", "#61AFEF", "#E06C75", "#828997",
        ],
    ),
    (
        "Dracula",
        [
            "#50FA7B", "#FF79C6", "#8BE9FD", "#F1FA8C", "#BD93F9", "#8BE9FD", "#FF5555", "#8292B0",
        ],
    ),
    (
        "Nord",
        [
            "#A3BE8C", "#88C0D0", "#81A1C1", "#EBCB8B", "#B48EAD", "#8FBCBB", "#BF616A", "#8996AB",
        ],
    ),
    (
        "Tokyo Night",
        [
            "#9ECE6A", "#BB9AF7", "#7DCFFF", "#9ECE6A", "#E0AF68", "#7AA2F7", "#F7768E", "#8089A8",
        ],
    ),
];

pub fn syntax_preset(index: usize) -> [String; 8] {
    SYNTAX_PRESETS[index.min(SYNTAX_PRESETS.len() - 1)]
        .1
        .map(str::to_owned)
}

/// The saved RGB values are the source of truth; preset names are derived.
pub fn matching_syntax_preset(palette: &[String; 8]) -> Option<usize> {
    SYNTAX_PRESETS.iter().position(|(_, colors)| {
        palette
            .iter()
            .zip(colors.iter().copied())
            .all(|(actual, expected)| actual.eq_ignore_ascii_case(expected))
    })
}

fn valid_syntax_color(color: &str) -> bool {
    color.len() == 7
        && color.starts_with('#')
        && color.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
}

pub fn normalize_syntax_colors(colors: &mut [String; 8]) {
    for (color, default) in colors.iter_mut().zip(SYNTAX_PRESETS[0].1) {
        if !valid_syntax_color(color) {
            *color = default.to_owned();
        } else {
            color.make_ascii_uppercase();
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub opacity: f64,
    pub blur: bool,
    pub font_family: String,
    pub font_size: u16,
    pub scrollback_lines: i64,
    pub background: String,
    pub foreground: String,
    pub cursor_shape: CursorShape,
    pub padding_x: u16,
    pub padding_y: u16,
    pub color_scheme: String,
    pub schemes: BTreeMap<String, ColorScheme>,
    pub default_profile: String,
    pub profiles: BTreeMap<String, Profile>,
    pub shortcuts: BTreeMap<String, Vec<String>>,
    pub tab_progress: bool,
    pub directory_tab_titles: bool,
    pub confirm_multiline_paste: bool,
    pub bash_prompt: Option<String>,
    pub bash_syntax_highlighting: bool,
    pub bash_autosuggestions: bool,
    pub bash_hide_exit_status: bool,
    pub bash_syntax_colors: [String; 8],
}

impl Default for Config {
    fn default() -> Self {
        Self {
            opacity: 0.72,
            blur: true,
            font_family: "Cascadia Mono".to_owned(),
            font_size: 12,
            scrollback_lines: 10_000,
            background: "#10121a".to_owned(),
            foreground: "#e8eaf0".to_owned(),
            cursor_shape: CursorShape::Block,
            padding_x: 10,
            padding_y: 8,
            color_scheme: String::new(),
            schemes: BTreeMap::new(),
            default_profile: String::new(),
            profiles: BTreeMap::from([(
                "Bash".into(),
                Profile {
                    shell: Some("/bin/bash".into()),
                    ..Profile::default()
                },
            )]),
            shortcuts: BTreeMap::new(),
            tab_progress: true,
            directory_tab_titles: false,
            confirm_multiline_paste: true,
            bash_prompt: None,
            bash_syntax_highlighting: false,
            bash_autosuggestions: false,
            bash_hide_exit_status: false,
            bash_syntax_colors: syntax_preset(0),
        }
    }
}

#[derive(Debug)]
pub struct ConfigLoadError {
    pub path: Option<PathBuf>,
    pub cause: io::Error,
}

impl Config {
    pub fn background_style(&self, blur_supported: bool) -> (f64, bool) {
        match (self.blur, blur_supported) {
            (true, false) => (1.0, false),
            (true, true) => (self.opacity, self.opacity < 1.0),
            (false, _) => (self.opacity, false),
        }
    }

    pub fn normalize(&mut self) {
        if !self.opacity.is_finite() {
            self.opacity = Self::default().opacity;
        }
        self.opacity = self.opacity.clamp(0.40, 1.0);
        self.font_size = self.font_size.clamp(7, 32);
        self.padding_x = self.padding_x.min(48);
        self.padding_y = self.padding_y.min(48);
        self.scrollback_lines = self.scrollback_lines.clamp(100, 200_000);
        if self.font_family.trim().is_empty() {
            self.font_family = Self::default().font_family;
        }
        normalize_syntax_colors(&mut self.bash_syntax_colors);
        // These colors are parsed by GTK. Invalid values fall back at render time.
    }

    pub fn path() -> Option<PathBuf> {
        let root = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|v| PathBuf::from(v).join(".config")))?;
        Some(root.join("veyl").join("config.toml"))
    }

    pub fn load() -> Result<Self, ConfigLoadError> {
        let path = Self::path().ok_or_else(|| ConfigLoadError {
            path: None,
            cause: io::Error::other("No HOME or XDG_CONFIG_HOME is set."),
        })?;
        let result = match read_settings(&path) {
            Ok((contents, _)) => toml::from_str::<Self>(&contents).map_err(io::Error::other),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(err),
        };
        let mut config = result.map_err(|cause| ConfigLoadError {
            path: Some(path),
            cause,
        })?;
        config.normalize();
        Ok(config)
    }

    pub fn save_changes(
        &self,
        previous: &Self,
        renamed: &BTreeMap<String, String>,
    ) -> io::Result<()> {
        let path = Self::path().ok_or_else(|| io::Error::other("no user config directory"))?;
        let path = resolve_settings_path(&path)?;
        let source = match read_settings(&path) {
            Ok((contents, _)) => contents,
            Err(err) if err.kind() == io::ErrorKind::NotFound => String::new(),
            Err(err) => return Err(err),
        };
        let content = self.update_document(previous, &source, renamed)?;
        if content != source {
            write_settings(&path, &content, 0o600)?;
        }
        Ok(())
    }

    fn update_document(
        &self,
        previous: &Self,
        source: &str,
        renamed: &BTreeMap<String, String>,
    ) -> io::Result<String> {
        let mut document = source
            .parse::<toml_edit::DocumentMut>()
            .map_err(io::Error::other)?;
        let mut previous = previous.clone();
        if let Some(profiles) = document
            .get_mut("profiles")
            .and_then(toml_edit::Item::as_table_like_mut)
        {
            let moved = renamed
                .iter()
                .filter_map(|(old, new)| profiles.remove(old).map(|item| (old, new, item)))
                .collect::<Vec<_>>();
            let moved_values = moved
                .iter()
                .filter_map(|(old, new, _)| {
                    previous
                        .profiles
                        .remove(*old)
                        .map(|profile| ((*new).clone(), profile))
                })
                .collect::<Vec<_>>();
            for (_, new, item) in moved {
                if profiles.contains_key(new) {
                    return Err(io::Error::other(format!(
                        "Profile {new} already exists in the configuration file"
                    )));
                }
                profiles.insert(new, item);
            }
            previous.profiles.extend(moved_values);
        }
        let previous = toml::Table::try_from(&previous).map_err(io::Error::other)?;
        let current = toml::Table::try_from(self).map_err(io::Error::other)?;
        let rendered = toml::to_string(self)
            .map_err(io::Error::other)?
            .parse::<toml_edit::DocumentMut>()
            .map_err(io::Error::other)?;
        merge_table(
            document.as_table_mut(),
            rendered.as_table(),
            &previous,
            &current,
        );
        let content = document.to_string();
        toml::from_str::<Self>(&content).map_err(io::Error::other)?;
        Ok(content)
    }
}

fn merge_table(
    document: &mut dyn toml_edit::TableLike,
    rendered: &dyn toml_edit::TableLike,
    previous: &toml::Table,
    current: &toml::Table,
) {
    for key in previous.keys() {
        if !current.contains_key(key) {
            document.remove(key);
        }
    }
    for (key, value) in current {
        let old = previous.get(key);
        if old == Some(value) {
            continue;
        }
        let item = rendered.get(key).expect("serialized config field");
        if let Some(existing) = document.get_mut(key) {
            if let (Some(table), Some(rendered), Some(value)) = (
                existing.as_table_like_mut(),
                item.as_table_like(),
                value.as_table(),
            ) {
                let empty = toml::Table::new();
                merge_table(
                    table,
                    rendered,
                    old.and_then(toml::Value::as_table).unwrap_or(&empty),
                    value,
                );
            } else {
                let mut replacement = item.clone();
                if let (Some(value), Some(original)) =
                    (replacement.as_value_mut(), existing.as_value())
                {
                    *value.decor_mut() = original.decor().clone();
                }
                *existing = replacement;
            }
        } else {
            document.insert(key, item.clone());
        }
    }
}

fn user_id() -> u32 {
    // geteuid takes no arguments and has no failure case.
    unsafe { libc::geteuid() }
}

fn validate_directory(path: &Path) -> io::Result<()> {
    for directory in path.ancestors() {
        let metadata = fs::metadata(directory)?;
        let writable_by_others = metadata.mode() & 0o022 != 0;
        let sticky_ancestor = directory != path && metadata.mode() & libc::S_ISVTX != 0;
        if !metadata.is_dir()
            || ![0, user_id()].contains(&metadata.uid())
            || (writable_by_others && !sticky_ancestor)
        {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!(
                    "Settings path has an unsafe directory: {}",
                    directory.display()
                ),
            ));
        }
    }
    Ok(())
}

fn validate_file(metadata: &fs::Metadata, writing: bool) -> io::Result<()> {
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Settings must be a regular file",
        ));
    }
    if !(metadata.uid() == user_id() || (!writing && metadata.uid() == 0))
        || metadata.mode() & 0o022 != 0
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Settings file has unsafe ownership or write permissions",
        ));
    }
    Ok(())
}

pub(crate) fn resolve_settings_path(path: &Path) -> io::Result<PathBuf> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_symlink() => {
            let parent = path
                .parent()
                .ok_or_else(|| io::Error::other("invalid settings path"))?;
            validate_directory(&fs::canonicalize(parent)?)?;
            fs::canonicalize(path)
        }
        Ok(_) => Ok(path.to_owned()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(path.to_owned()),
        Err(err) => Err(err),
    }
}

pub(crate) fn read_settings(path: &Path) -> io::Result<(String, fs::Metadata)> {
    let path = fs::canonicalize(resolve_settings_path(path)?)?;
    validate_directory(
        path.parent()
            .ok_or_else(|| io::Error::other("invalid settings path"))?,
    )?;
    validate_file(&fs::symlink_metadata(&path)?, false)?;
    // Do not block opening a pipe if a regular file was replaced since resolution.
    let mut file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(&path)?;
    let metadata = file.metadata()?;
    validate_file(&metadata, false)?;
    let mut contents = String::new();
    file.read_to_string(&mut contents)?;
    Ok((contents, metadata))
}

pub(crate) fn write_settings(path: &Path, contents: &str, mode: u32) -> io::Result<()> {
    static NEXT_FILE: AtomicU64 = AtomicU64::new(0);
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("invalid config path"))?;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(parent)?;
    let parent = fs::canonicalize(parent)?;
    validate_directory(&parent)?;
    let path = parent.join(
        path.file_name()
            .ok_or_else(|| io::Error::other("invalid settings filename"))?,
    );
    match fs::symlink_metadata(&path) {
        Ok(metadata) => validate_file(&metadata, true)?,
        Err(err) if err.kind() == io::ErrorKind::NotFound => (),
        Err(err) => return Err(err),
    }
    let (temp, mut file) = loop {
        let id = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
        let temp = path.with_extension(format!("{}.{id}.tmp", std::process::id()));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)
        {
            Ok(file) => break (temp, file),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    };
    let result = file
        .write_all(contents.as_bytes())
        .and_then(|()| file.set_permissions(fs::Permissions::from_mode(mode & !0o022)))
        .and_then(|()| file.sync_all());
    drop(file);
    let result = result.and_then(|()| fs::rename(&temp, &path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{matching_syntax_preset, syntax_preset, Config, SYNTAX_PRESETS};

    struct TestDirectory(std::path::PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let path = std::env::temp_dir()
                .join(format!("veyl-config-{}", gtk::glib::uuid_string_random()));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn protects_settings_files_and_keeps_safe_dotfile_links() {
        use std::fs;
        use std::os::unix::fs::{symlink, PermissionsExt};
        let root = TestDirectory::new();
        let target = root.0.join("dotfile");
        let link = root.0.join("config.toml");
        super::write_settings(&target, "blur = true", 0o600).unwrap();
        symlink(&target, &link).unwrap();
        let resolved = super::resolve_settings_path(&link).unwrap();
        super::write_settings(&resolved, "blur = false", 0o600).unwrap();
        assert_eq!(super::read_settings(&link).unwrap().0, "blur = false");
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(
            fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o600
        );

        fs::set_permissions(&target, fs::Permissions::from_mode(0o666)).unwrap();
        assert!(super::read_settings(&link).is_err());
        assert!(super::write_settings(&target, "replacement", 0o600).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "blur = false");

        let unsafe_parent = root.0.join("shared");
        fs::create_dir(&unsafe_parent).unwrap();
        fs::set_permissions(&unsafe_parent, fs::Permissions::from_mode(0o777)).unwrap();
        let nested = unsafe_parent.join("private");
        assert!(super::write_settings(&nested.join("config.toml"), "replacement", 0o600).is_err());
    }

    #[test]
    fn settings_reject_nonregular_files() {
        let root = TestDirectory::new();
        let fifo = root.0.join("settings-pipe");
        assert!(std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success());
        assert!(super::read_settings(&fifo).is_err());
        assert!(super::write_settings(&fifo, "replacement", 0o600).is_err());
    }

    #[test]
    fn default_is_valid() {
        let mut config = Config::default();
        config.normalize();
        assert!((0.4..=1.0).contains(&config.opacity));
        assert!(config.font_size >= 7);
    }

    #[test]
    fn shell_integration_is_opt_in_and_preserves_unrelated_settings() {
        let source = "# Existing settings\nopacity = 0.8\nfuture_option = true\n";
        let previous: Config = toml::from_str(source).unwrap();
        assert!(!previous.bash_syntax_highlighting);
        assert!(!previous.bash_autosuggestions);
        assert!(!previous.bash_hide_exit_status);
        let draft = Config {
            bash_syntax_highlighting: true,
            bash_autosuggestions: true,
            bash_hide_exit_status: true,
            ..previous.clone()
        };
        let updated = draft
            .update_document(&previous, source, &Default::default())
            .unwrap();
        assert!(updated.contains("# Existing settings"));
        assert!(updated.contains("future_option = true"));
        let saved: Config = toml::from_str(&updated).unwrap();
        assert!(saved.bash_syntax_highlighting);
        assert!(saved.bash_autosuggestions);
        assert!(saved.bash_hide_exit_status);
        assert_eq!(saved.opacity, 0.8);
    }

    #[test]
    fn syntax_colors_are_bounded_and_persisted() {
        let original = Config::default();
        let mut draft = original.clone();
        draft.bash_syntax_colors = syntax_preset(2);
        draft.bash_syntax_colors[0] = "#abcdef".into();
        draft.bash_syntax_colors[1] = "$(touch /tmp/invalid)".into();
        draft.normalize();
        assert_eq!(draft.bash_syntax_colors[0], "#ABCDEF");
        assert_eq!(draft.bash_syntax_colors[1], SYNTAX_PRESETS[0].1[1]);
        let source = "# existing\nfuture_option = true\n";
        let updated = draft
            .update_document(&original, source, &Default::default())
            .unwrap();
        assert!(updated.contains("# existing"));
        assert!(updated.contains("future_option = true"));
        let saved: Config = toml::from_str(&updated).unwrap();
        assert_eq!(saved.bash_syntax_colors, draft.bash_syntax_colors);
    }

    #[test]
    fn syntax_preset_identity_follows_saved_colors() {
        let original = Config::default();
        for index in 0..SYNTAX_PRESETS.len() {
            let palette = syntax_preset(index);
            assert_eq!(matching_syntax_preset(&palette), Some(index));
            let lower = palette.clone().map(|color| color.to_ascii_lowercase());
            assert_eq!(matching_syntax_preset(&lower), Some(index));
            let draft = Config {
                bash_syntax_colors: palette,
                ..original.clone()
            };
            let updated = draft
                .update_document(&original, "", &Default::default())
                .unwrap();
            let saved: Config = toml::from_str(&updated).unwrap();
            assert_eq!(
                matching_syntax_preset(&saved.bash_syntax_colors),
                Some(index)
            );
        }

        let mut custom = syntax_preset(2);
        custom[0] = "#123456".into();
        assert_eq!(matching_syntax_preset(&custom), None);
        custom[0] = SYNTAX_PRESETS[2].1[0].into();
        assert_eq!(matching_syntax_preset(&custom), Some(2));
        assert_eq!(matching_syntax_preset(&syntax_preset(0)), Some(0));
    }

    #[test]
    fn invalid_user_values_are_bounded() {
        let mut config = Config {
            opacity: f64::NAN,
            font_size: 99,
            scrollback_lines: -10,
            font_family: "  ".into(),
            ..Config::default()
        };
        config.normalize();
        assert_eq!(config.opacity, Config::default().opacity);
        assert_eq!(config.font_size, 32);
        assert_eq!(config.scrollback_lines, 100);
        assert_eq!(config.font_family, Config::default().font_family);
    }

    #[test]
    fn unknown_fields_are_ignored_for_future_compatibility() {
        let content = "opacity = 0.75\nfuture_option = true\n";
        let config: Config = toml::from_str(content).expect("config should parse");
        assert_eq!(config.opacity, 0.75);
        assert!(config.blur);
    }

    #[test]
    fn editing_appearance_preserves_manual_settings_and_comments() {
        let source =
            "# My settings\nfont_size = 12 # points\nopacity = 0.95\n\n[future]\nflag = true\n";
        let previous = Config::default();
        let draft = Config {
            font_size: 16,
            padding_x: 14,
            ..previous.clone()
        };
        let result = draft
            .update_document(&previous, source, &Default::default())
            .unwrap();
        assert!(result.starts_with("# My settings\nfont_size = 16 # points\nopacity = 0.95"));
        assert!(result.contains("[future]\nflag = true"));
        let saved: Config = toml::from_str(&result).unwrap();
        assert_eq!(saved.font_size, 16);
        assert_eq!(saved.padding_x, 14);
        assert_eq!(saved.opacity, 0.95);
        assert!(draft
            .update_document(&previous, "font_size = [", &Default::default())
            .is_err());
    }

    #[test]
    fn shortcut_edits_keep_profile_and_unrelated_override_comments() {
        let source = "[shortcuts]\ncopy = [\"<Primary><Shift>c\"] # clipboard\nfuture = [] # leave it\n[profiles.Projects]\ndirectory = \"~/Projects\" # workspace\n";
        let previous: Config = toml::from_str(source).unwrap();
        let mut edited = previous.clone();
        edited
            .shortcuts
            .insert("copy".into(), vec!["<Primary><Shift>y".into()]);
        let output = edited
            .update_document(&previous, source, &Default::default())
            .unwrap();
        assert!(output.contains("# clipboard"));
        assert!(output.contains("future = [] # leave it"));
        assert!(output.contains("directory = \"~/Projects\" # workspace"));
        assert_eq!(
            toml::from_str::<Config>(&output).unwrap().shortcuts["copy"],
            vec!["<Primary><Shift>y"]
        );
    }

    #[test]
    fn background_style_respects_capability_and_user_preference() {
        let mut config = Config::default();
        assert_eq!(config.background_style(true), (config.opacity, true));
        assert_eq!(config.background_style(false), (1.0, false));
        config.blur = false;
        assert_eq!(config.background_style(false), (config.opacity, false));
        assert_eq!(config.background_style(true), (config.opacity, false));
        config.blur = true;
        config.opacity = 1.0;
        assert_eq!(config.background_style(true), (1.0, false));
    }
}
