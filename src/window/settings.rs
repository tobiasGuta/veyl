use super::profiles;
use super::{appearance_color, apply_terminal_appearance, shortcuts, themes};
use crate::config::{
    matching_syntax_preset, syntax_preset, Config, CursorShape, SYNTAX_LABELS, SYNTAX_PRESETS,
};
use gtk::accessible::Property;
use gtk::prelude::*;
use gtk::{glib, pango};
use std::{io, rc::Rc};
use vte4::prelude::*;

const CURSORS: [CursorShape; 3] = [
    CursorShape::Block,
    CursorShape::Beam,
    CursorShape::Underline,
];

struct Form {
    font: gtk::FontDialogButton,
    size: gtk::SpinButton,
    foreground: gtk::ColorDialogButton,
    background: gtk::ColorDialogButton,
    cursor: gtk::DropDown,
    scheme: gtk::ListBox,
    blur: gtk::Switch,
    opacity: gtk::Scale,
    scheme_names: Vec<String>,
    progress: gtk::Switch,
    directory_titles: gtk::Switch,
    confirm_paste: gtk::Switch,
    syntax_highlighting: gtk::Switch,
    autosuggestions: gtk::Switch,
    hide_exit_status: gtk::Switch,
    syntax_colors: [gtk::ColorDialogButton; 8],
    padding_x: gtk::SpinButton,
    padding_y: gtk::SpinButton,
    preview: vte4::Terminal,
    original: Config,
}

impl Form {
    fn draft(&self) -> Config {
        Config {
            font_family: self
                .font
                .font_desc()
                .and_then(|font| font.family())
                .map_or_else(
                    || self.original.font_family.clone(),
                    |family| family.to_string(),
                ),
            font_size: self.size.value_as_int() as u16,
            foreground: color_setting(&self.foreground, &self.original.foreground, "#e8eaf0"),
            background: color_setting(&self.background, &self.original.background, "#10121a"),
            cursor_shape: CURSORS
                .get(self.cursor.selected() as usize)
                .copied()
                .unwrap_or_default(),
            tab_progress: self.progress.is_active(),
            directory_tab_titles: self.directory_titles.is_active(),
            confirm_multiline_paste: self.confirm_paste.is_active(),
            bash_syntax_highlighting: self.syntax_highlighting.is_active(),
            bash_autosuggestions: self.autosuggestions.is_active(),
            bash_hide_exit_status: self.hide_exit_status.is_active(),
            bash_syntax_colors: self.syntax_palette(),
            blur: self.blur.is_active(),
            opacity: if self.opacity.value() == self.original.opacity * 100.0 {
                self.original.opacity
            } else {
                self.opacity.value() / 100.0
            },
            color_scheme: self
                .scheme_names
                .get(
                    self.scheme
                        .selected_row()
                        .map_or(0, |row| row.index() as usize),
                )
                .cloned()
                .unwrap_or_default(),
            padding_x: self.padding_x.value_as_int() as u16,
            padding_y: self.padding_y.value_as_int() as u16,
            ..self.original.clone()
        }
    }

    fn syntax_palette(&self) -> [String; 8] {
        self.syntax_colors.each_ref().map(|button| {
            let color = button.rgba();
            format!(
                "#{:02X}{:02X}{:02X}",
                (color.red() * 255.0).round() as u8,
                (color.green() * 255.0).round() as u8,
                (color.blue() * 255.0).round() as u8,
            )
        })
    }

    fn load_syntax_palette(&self, palette: &[String; 8]) {
        for ((button, color), fallback) in self
            .syntax_colors
            .iter()
            .zip(palette)
            .zip(SYNTAX_PRESETS[0].1)
        {
            button.set_rgba(&appearance_color(color, fallback));
        }
    }

    fn load(&self, config: &Config) {
        self.confirm_paste
            .set_active(config.confirm_multiline_paste);
        self.syntax_highlighting
            .set_active(config.bash_syntax_highlighting);
        self.autosuggestions.set_active(config.bash_autosuggestions);
        self.hide_exit_status
            .set_active(config.bash_hide_exit_status);
        self.load_syntax_palette(&config.bash_syntax_colors);
        self.load_appearance(config);
        self.select_scheme(&config.color_scheme);
    }

    fn load_appearance(&self, config: &Config) {
        let mut font = pango::FontDescription::new();
        font.set_family(&config.font_family);
        self.font.set_font_desc(&font);
        self.size.set_value(f64::from(config.font_size));
        self.foreground
            .set_rgba(&appearance_color(&config.foreground, "#e8eaf0"));
        self.background
            .set_rgba(&appearance_color(&config.background, "#10121a"));
        self.cursor.set_selected(
            CURSORS
                .iter()
                .position(|shape| *shape == config.cursor_shape)
                .unwrap_or_default() as u32,
        );
        self.blur.set_active(config.blur);
        self.opacity.set_value(config.opacity * 100.0);
        self.progress.set_active(config.tab_progress);
        self.directory_titles
            .set_active(config.directory_tab_titles);
        self.padding_x.set_value(f64::from(config.padding_x));
        self.padding_y.set_value(f64::from(config.padding_y));
    }

    fn select_scheme(&self, name: &str) {
        let index = self
            .scheme_names
            .iter()
            .position(|item| item == name)
            .unwrap_or_default();
        self.scheme
            .select_row(self.scheme.row_at_index(index as i32).as_ref());
    }

    fn refresh_preview(&self) {
        let draft = self.draft();
        apply_terminal_appearance(&self.preview, &draft);
        self.preview
            .set_color_background(&appearance_color(&draft.background, "#10121a"));
        self.preview.set_margin_start(i32::from(draft.padding_x));
        self.preview.set_margin_end(i32::from(draft.padding_x));
        self.preview.set_margin_top(i32::from(draft.padding_y));
        self.preview.set_margin_bottom(i32::from(draft.padding_y));
    }
}

fn color_setting(button: &gtk::ColorDialogButton, original: &str, fallback: &str) -> String {
    let color = button.rgba();
    if color == appearance_color(original, fallback) {
        original.to_owned()
    } else {
        color.to_str().to_string()
    }
}

pub(super) struct Workspace {
    pub surface: gtk::Box,
    pub pages: gtk::Stack,
}

pub(super) fn build(
    original: &Config,
    blur_supported: bool,
    save: impl Fn(Config, std::collections::BTreeMap<String, String>) -> io::Result<()> + 'static,
    dismiss: impl Fn() + Clone + 'static,
) -> Workspace {
    let color_dialog = gtk::ColorDialog::builder().with_alpha(false).build();
    let font = gtk::FontDialogButton::new(Some(gtk::FontDialog::new()));
    font.set_level(gtk::FontLevel::Family);
    let mut scheme_names = themes::names(original);
    if !scheme_names.contains(&original.color_scheme) {
        scheme_names.push(original.color_scheme.clone());
    }
    let scheme = gtk::ListBox::new();
    scheme.add_css_class("veyl-schemes");
    for name in &scheme_names {
        let item = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        if let Some(colors) = themes::resolve(original, name)
            .as_ref()
            .and_then(themes::palette)
        {
            let swatches = gtk::DrawingArea::new();
            swatches.set_content_width(80);
            swatches.set_content_height(20);
            swatches.set_valign(gtk::Align::Center);
            swatches.set_draw_func(move |_, cr, _, _| {
                for (index, color) in colors.iter().enumerate() {
                    cr.set_source_rgb(
                        color.red().into(),
                        color.green().into(),
                        color.blue().into(),
                    );
                    cr.rectangle((index % 8 * 10) as f64, (index / 8 * 10) as f64, 9.0, 9.0);
                    let _ = cr.fill();
                }
            });
            item.append(&swatches);
        }
        let label = gtk::Label::new(Some(if name.is_empty() { "VTE default" } else { name }));
        label.set_wrap(true);
        label.set_xalign(0.0);
        item.append(&label);
        scheme.append(&item);
    }
    let opacity = gtk::Scale::with_range(gtk::Orientation::Horizontal, 40.0, 100.0, 1.0);
    opacity.set_width_request(135);
    opacity.set_draw_value(true);
    opacity.set_value_pos(gtk::PositionType::Right);
    opacity.set_format_value_func(|_, value| format!("{value:.0}%"));
    let form = Rc::new(Form {
        scheme,
        blur: gtk::Switch::new(),
        opacity,
        scheme_names,
        progress: gtk::Switch::new(),
        directory_titles: gtk::Switch::new(),
        confirm_paste: gtk::Switch::new(),
        syntax_highlighting: gtk::Switch::new(),
        autosuggestions: gtk::Switch::new(),
        hide_exit_status: gtk::Switch::new(),
        syntax_colors: std::array::from_fn(|_| {
            gtk::ColorDialogButton::new(Some(color_dialog.clone()))
        }),
        font,
        size: gtk::SpinButton::with_range(7.0, 32.0, 1.0),
        foreground: gtk::ColorDialogButton::new(Some(color_dialog.clone())),
        background: gtk::ColorDialogButton::new(Some(color_dialog)),
        cursor: gtk::DropDown::from_strings(&["Block", "Beam", "Underline"]),
        padding_x: gtk::SpinButton::with_range(0.0, 48.0, 1.0),
        padding_y: gtk::SpinButton::with_range(0.0, 48.0, 1.0),
        preview: vte4::Terminal::new(),
        original: original.clone(),
    });
    form.load(original);
    form.preview.set_size(30, 4);
    form.preview.set_can_focus(false);
    form.preview
        .update_property(&[Property::Label("Terminal appearance preview")]);
    form.preview
        .feed(b"$ printf 'Hello, Veyl!\\n'\r\n\x1b[32mHello, Veyl!\x1b[0m\r\n$ ");
    form.refresh_preview();

    let surface = gtk::Box::new(gtk::Orientation::Vertical, 0);
    surface.add_css_class("veyl-settings");
    let layout = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    layout.set_vexpand(true);
    surface.append(&layout);

    let pages = gtk::Stack::new();
    pages.set_hexpand(true);
    let sidebar = gtk::StackSidebar::new();
    sidebar.set_stack(&pages);
    sidebar.add_css_class("veyl-settings-nav");
    sidebar.update_property(&[Property::Label("Settings sections")]);
    layout.append(&sidebar);
    layout.append(&pages);

    let appearance = page(&pages, "appearance", "Appearance", None);
    let rows: [(&str, &gtk::Widget, &str); 11] = [
        ("Font family", form.font.upcast_ref(), "font-desc"),
        ("Font size (pt)", form.size.upcast_ref(), "value"),
        ("Text color", form.foreground.upcast_ref(), "rgba"),
        ("Background tint", form.background.upcast_ref(), "rgba"),
        ("Frosted background", form.blur.upcast_ref(), "active"),
        ("Background opacity", form.opacity.upcast_ref(), "value"),
        ("Cursor shape", form.cursor.upcast_ref(), "selected"),
        ("Show tab progress", form.progress.upcast_ref(), "active"),
        (
            "Show directory in tab title",
            form.directory_titles.upcast_ref(),
            "active",
        ),
        (
            "Horizontal padding (px)",
            form.padding_x.upcast_ref(),
            "value",
        ),
        (
            "Vertical padding (px)",
            form.padding_y.upcast_ref(),
            "value",
        ),
    ];
    let preview_frame = gtk::Frame::new(Some("Terminal preview"));
    preview_frame.set_child(Some(
        &gtk::ScrolledWindow::builder()
            .min_content_height(108)
            .child(&form.preview)
            .build(),
    ));
    appearance.append(&preview_frame);
    for (text, control, property) in rows {
        append_row(&appearance, text, control);
        control.connect_notify_local(
            Some(property),
            glib::clone!(
                #[weak]
                form,
                move |_, _| form.refresh_preview()
            ),
        );
    }
    if !blur_supported {
        let help =
            description("Blur is unavailable on this display. Turn it off to adjust transparency.");
        help.set_visible(form.blur.is_active());
        form.opacity.set_sensitive(!form.blur.is_active());
        form.blur.connect_active_notify(glib::clone!(
            #[weak]
            help,
            #[weak(rename_to = opacity)]
            form.opacity,
            move |blur| {
                help.set_visible(blur.is_active());
                opacity.set_sensitive(!blur.is_active());
            }
        ));
        appearance.append(&help);
    }

    let schemes = page(
        &pages,
        "schemes",
        "Color schemes",
        Some("Choose the ANSI palette for terminals that use the default scheme."),
    );
    schemes.append(&form.scheme);
    form.scheme.connect_row_selected(glib::clone!(
        #[weak]
        form,
        move |_, _| form.refresh_preview()
    ));
    let sample = vte4::Terminal::new();
    sample.set_can_focus(false);
    sample.set_size(24, 2);
    sample.update_property(&[Property::Label("Color scheme preview")]);
    let sample_scroll = gtk::ScrolledWindow::builder()
        .min_content_height(74)
        .child(&sample)
        .build();
    schemes.append(&sample_scroll);
    sample.feed(b"\x1b[31mRed \x1b[32mGreen \x1b[33mYellow \x1b[34mBlue\x1b[0m");
    let refresh_sample = |form: &Form, sample: &vte4::Terminal| {
        let draft = form.draft();
        apply_terminal_appearance(sample, &draft);
        sample.set_color_background(&appearance_color(&draft.background, "#10121a"));
    };
    refresh_sample(&form, &sample);
    form.scheme.connect_row_selected(glib::clone!(
        #[weak]
        form,
        #[weak]
        sample,
        move |_, _| refresh_sample(&form, &sample)
    ));
    pages.connect_visible_child_name_notify(glib::clone!(
        #[weak]
        form,
        #[weak]
        sample,
        move |_| refresh_sample(&form, &sample)
    ));

    let profiles = page(
        &pages,
        "profiles",
        "Profiles",
        Some("The + button opens the default profile. Open other profiles from the tab menu."),
    );
    let profile_editor = profiles::Editor::new(&profiles, original);
    let prompt_page = page(
        &pages,
        "prompt",
        "Shell prompt",
        Some("Customize the Bash prompt for new Veyl tabs and panes. Leave the editor empty to use your shell’s prompt."),
    );
    let bash_prompt = build_prompt_editor(&prompt_page, original.bash_prompt.as_deref());
    let shell = page(
        &pages,
        "shell-integration",
        "Shell integration",
        Some("Optional Bash line editing with an installed ble.sh. Changes apply to new panes."),
    );
    append_row(
        &shell,
        "Syntax highlighting",
        form.syntax_highlighting.upcast_ref(),
    );
    append_row(&shell, "Autosuggestions", form.autosuggestions.upcast_ref());
    append_row(
        &shell,
        "Hide ble.sh exit-status messages",
        form.hide_exit_status.upcast_ref(),
    );
    shell.append(&description(
        "Enable this if your own Bash prompt already reports failed commands.",
    ));
    let help = description(
        "Install ble.sh separately at ~/.local/share/blesh/ble.sh. Veyl never downloads it or edits your .bashrc. Existing ble.sh sessions configured by .bashrc keep their own settings.",
    );
    help.add_css_class("veyl-hint");
    shell.append(&help);
    let colors = page(
        &pages,
        "syntax-colors",
        "Syntax colors",
        Some("Customize Veyl-managed ble.sh colors for new Bash sessions."),
    );
    let mut preset_names = SYNTAX_PRESETS.map(|(name, _)| name).to_vec();
    preset_names.push("Custom");
    let preset = gtk::DropDown::from_strings(&preset_names);
    sync_syntax_preset(&form, &preset);
    let apply_preset = gtk::Button::with_label("Apply preset");
    apply_preset.set_sensitive((preset.selected() as usize) < SYNTAX_PRESETS.len());
    preset.connect_selected_notify(glib::clone!(
        #[weak]
        form,
        #[weak]
        apply_preset,
        move |preset| {
            // Custom describes the current RGB values, not a loadable preset.
            if preset.selected() as usize == SYNTAX_PRESETS.len() {
                if let Some(index) = matching_syntax_preset(&form.syntax_palette()) {
                    preset.set_selected(index as u32);
                }
            }
            apply_preset.set_sensitive((preset.selected() as usize) < SYNTAX_PRESETS.len());
        }
    ));
    let preset_controls = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    preset_controls.append(&preset);
    preset_controls.append(&apply_preset);
    append_row(&colors, "Palette preset", preset_controls.upcast_ref());
    apply_preset.connect_clicked(glib::clone!(
        #[weak]
        form,
        #[weak]
        preset,
        move |_| {
            let index = preset.selected() as usize;
            if index < SYNTAX_PRESETS.len() {
                form.load_syntax_palette(&syntax_preset(index));
                sync_syntax_preset(&form, &preset);
            }
        }
    ));
    for (label, button) in SYNTAX_LABELS.iter().zip(&form.syntax_colors) {
        append_row(&colors, label, button.upcast_ref());
    }
    let syntax_preview = gtk::Label::new(None);
    syntax_preview.set_xalign(0.0);
    syntax_preview.set_selectable(true);
    syntax_preview.set_wrap(true);
    let preview_frame = gtk::Frame::new(Some("Illustrative preview"));
    syntax_preview.set_margin_top(12);
    syntax_preview.set_margin_bottom(12);
    syntax_preview.set_margin_start(12);
    syntax_preview.set_margin_end(12);
    preview_frame.set_child(Some(&syntax_preview));
    colors.append(&preview_frame);
    refresh_syntax_preview(&form, &syntax_preview);
    for button in &form.syntax_colors {
        button.connect_notify_local(
            Some("rgba"),
            glib::clone!(
                #[weak]
                form,
                #[weak]
                syntax_preview,
                #[weak]
                preset,
                move |_, _| {
                    refresh_syntax_preview(&form, &syntax_preview);
                    sync_syntax_preset(&form, &preset);
                }
            ),
        );
    }
    colors.append(&description(
        "Preview is illustrative. ble.sh distinguishes additional token and warning types. Changes apply after Save in a new Bash pane.",
    ));
    let shortcuts = page(
        &pages,
        "shortcuts",
        "Keyboard shortcuts",
        Some("Press a key combination in a field. Clear a field to unbind that action."),
    );
    let editor = Rc::new(shortcuts::Editor::new(&shortcuts, original));

    let interaction = page(&pages, "interaction", "Interaction", None);
    append_row(
        &interaction,
        "Confirm multiline paste",
        form.confirm_paste.upcast_ref(),
    );

    let error = description("");
    error.add_css_class("error");
    error.set_visible(false);
    surface.append(&error);

    let footer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    footer.add_css_class("veyl-settings-footer");
    let reset = gtk::Button::with_label("Reset to defaults");
    reset.connect_clicked(glib::clone!(
        #[weak]
        form,
        #[weak]
        editor,
        #[weak]
        pages,
        #[weak]
        profile_editor,
        #[weak]
        bash_prompt,
        move |_| {
            match pages.visible_child_name().as_deref() {
                Some("shortcuts") => editor.reset(),
                Some("schemes") => form.select_scheme(""),
                Some("profiles") => profile_editor.default.set_selected(0),
                Some("prompt") => bash_prompt.set_text(""),
                Some("syntax-colors") => form.load_syntax_palette(&syntax_preset(0)),
                Some("shell-integration") => {
                    form.syntax_highlighting.set_active(false);
                    form.autosuggestions.set_active(false);
                    form.hide_exit_status.set_active(false);
                }
                Some("interaction") => form
                    .confirm_paste
                    .set_active(Config::default().confirm_multiline_paste),
                _ => form.load_appearance(&Config::default()),
            }
        }
    ));
    footer.append(&reset);
    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    footer.append(&spacer);
    let apply = gtk::Button::with_label("Save");
    apply.add_css_class("suggested-action");
    apply.connect_clicked({
        let dismiss = dismiss.clone();
        let pages = pages.downgrade();
        move |_| {
            for field in [&form.size, &form.padding_x, &form.padding_y] {
                field.update();
            }
            let shortcuts = match editor.draft() {
                Ok(shortcuts) => shortcuts,
                Err(message) => {
                    if let Some(pages) = pages.upgrade() {
                        pages.set_visible_child_name("shortcuts");
                    }
                    error.set_text(&message);
                    error.set_visible(true);
                    return;
                }
            };
            let mut draft = form.draft();
            draft.shortcuts = shortcuts;
            let prompt = prompt_text(&bash_prompt);
            if let Err(message) = crate::prompt::validate(&prompt) {
                if let Some(pages) = pages.upgrade() {
                    pages.set_visible_child_name("prompt");
                }
                error.set_text(&message.to_string());
                error.set_visible(true);
                return;
            }
            draft.bash_prompt = (!prompt.is_empty()).then_some(prompt);
            let profile_edit = match profile_editor.draft() {
                Ok(edit) => edit,
                Err(message) => {
                    if let Some(pages) = pages.upgrade() {
                        pages.set_visible_child_name("profiles");
                    }
                    error.set_text(&message);
                    error.set_visible(true);
                    return;
                }
            };
            draft.profiles = profile_edit.profiles;
            draft.default_profile = profile_edit.default;
            match save(draft, profile_edit.renamed) {
                Ok(()) => dismiss(),
                Err(message) => {
                    error.set_text(&format!("Could not save settings. {message}"));
                    error.set_visible(true);
                }
            }
        }
    });
    footer.append(&apply);
    let cancel = gtk::Button::with_label("Discard changes");
    cancel.connect_clicked(move |_| dismiss());
    footer.append(&cancel);
    surface.append(&footer);

    Workspace { surface, pages }
}

fn sync_syntax_preset(form: &Form, preset: &gtk::DropDown) {
    let index = matching_syntax_preset(&form.syntax_palette()).unwrap_or(SYNTAX_PRESETS.len());
    preset.set_selected(index as u32);
}

fn refresh_syntax_preview(form: &Form, preview: &gtk::Label) {
    let [cmd, builtin, flag, string, variable, path, error, ghost] = form.syntax_palette();
    preview.set_markup(&format!(
        "<tt><span foreground=\"{cmd}\">git</span> log <span foreground=\"{flag}\">--oneline</span>\n\
         <span foreground=\"{builtin}\">echo</span> <span foreground=\"{string}\">&quot;Hello&quot;</span> <span foreground=\"{variable}\">$HOME</span>\n\
         <span foreground=\"{builtin}\">cd</span> <span foreground=\"{path}\">/mnt/Development</span>\n\
         <span foreground=\"{error}\">gittstatus</span>\n\
         <span foreground=\"{cmd}\">git</span> <span foreground=\"{ghost}\">status --short</span></tt>"
    ));
}

fn build_prompt_editor(body: &gtk::Box, original: Option<&str>) -> gtk::TextBuffer {
    let input = gtk::TextView::builder()
        .monospace(true)
        .wrap_mode(gtk::WrapMode::Char)
        .top_margin(8)
        .bottom_margin(8)
        .left_margin(10)
        .right_margin(10)
        .build();
    input.update_property(&[Property::Label("Custom Bash prompt")]);
    let buffer = input.buffer();
    buffer.set_text(original.unwrap_or_default());
    let presets = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .column_spacing(4)
        .build();
    for (label, value) in [
        ("Shell default", ""),
        ("Minimal", "❯ "),
        ("Directory", r"\w ❯ "),
        ("Classic", r"\u@\h:\w\$ "),
        ("Two lines", r"╭─⟡─\u in \w\n╰─❯ "),
    ] {
        let preset = gtk::Button::with_label(label);
        preset.connect_clicked(glib::clone!(
            #[weak]
            buffer,
            move |_| buffer.set_text(value)
        ));
        presets.insert(&preset, -1);
    }
    body.append(&presets);
    body.append(
        &gtk::ScrolledWindow::builder()
            .min_content_height(90)
            .child(&input)
            .build(),
    );
    let smart = gtk::Expander::new(Some("Smart Bash prompt"));
    let options = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let existing = original.unwrap_or_default();
    let is_smart = existing.contains("__veyl_smart_");
    let toggles = crate::prompt::SMART_SEGMENTS.map(|(label, segment)| {
        let toggle = gtk::CheckButton::with_label(label);
        toggle.set_active(!is_smart || existing.contains(segment));
        options.append(&toggle);
        toggle
    });
    let insert = gtk::Button::with_label("Insert smart prompt");
    insert.set_halign(gtk::Align::Start);
    insert.connect_clicked(glib::clone!(
        #[weak]
        buffer,
        move |_| {
            let enabled = std::array::from_fn(|index| toggles[index].is_active());
            buffer.set_text(&crate::prompt::smart_prompt(&enabled));
        }
    ));
    options.append(&insert);
    smart.set_child(Some(&options));
    smart.set_expanded(is_smart);
    body.append(&smart);
    let help = description(
        r"Use Bash PS1 syntax. \u is your username, \w is the current folder, and \n starts a new line.",
    );
    help.add_css_class("veyl-hint");
    body.append(&help);
    let preview = description("");
    preview.add_css_class("monospace");
    preview.add_css_class("veyl-settings-row");
    let update_preview = {
        let preview = preview.downgrade();
        move |buffer: &gtk::TextBuffer| {
            if let Some(preview) = preview.upgrade() {
                let text = prompt_text(buffer);
                let sample = if text.is_empty() {
                    "Your shell’s default prompt".into()
                } else {
                    crate::prompt::preview_template(&text)
                        .replace(r"\u", "user")
                        .replace(r"\w", "~/Projects")
                        .replace(r"\h", "fedora")
                        .replace(r"\n", "\n")
                        .replace(r"\$", "$")
                };
                preview.set_text(&sample);
            }
        }
    };
    body.append(&description("Text preview"));
    body.append(&preview);
    update_preview(&buffer);
    buffer.connect_changed(update_preview);

    let status = description("");
    status.set_visible(false);
    status.add_css_class("veyl-hint");
    let apply = gtk::Button::with_label("Apply to .bashrc…");
    apply.set_sensitive(!prompt_text(&buffer).is_empty());
    buffer.connect_changed(glib::clone!(
        #[weak]
        apply,
        move |buffer| apply.set_sensitive(!prompt_text(buffer).is_empty())
    ));
    apply.connect_clicked(glib::clone!(
        #[weak]
        buffer,
        #[weak]
        status,
        move |button| confirm_bashrc_edit(button, &status, Some(prompt_text(&buffer)))
    ));
    let remove = gtk::Button::with_label("Remove Veyl prompt from .bashrc…");
    remove.connect_clicked(glib::clone!(
        #[weak]
        status,
        move |button| confirm_bashrc_edit(button, &status, None)
    ));
    let actions = gtk::Box::new(gtk::Orientation::Vertical, 6);
    actions.set_halign(gtk::Align::Start);
    actions.append(&apply);
    actions.append(&remove);
    body.append(&actions);
    body.append(&status);
    buffer
}

fn prompt_text(buffer: &gtk::TextBuffer) -> String {
    buffer
        .text(&buffer.start_iter(), &buffer.end_iter(), true)
        .into()
}

fn confirm_bashrc_edit(button: &gtk::Button, status: &gtk::Label, prompt: Option<String>) {
    let Some(window) = button.root().and_downcast::<gtk::Window>() else {
        return;
    };
    let path = match crate::prompt::bashrc() {
        Ok(path) => path,
        Err(error) => {
            status.set_text(&format!("Could not find .bashrc. {error}"));
            status.set_visible(true);
            return;
        }
    };
    status.set_visible(false);
    let (message, summary, action) = if prompt.is_some() {
        (
            "Apply this prompt to .bashrc?",
            "Veyl adds or replaces its own prompt block. This affects new Bash sessions that read this file, including other terminals.",
            "Apply to .bashrc",
        )
    } else {
        (
            "Remove the Veyl prompt from .bashrc?",
            "Veyl removes its own prompt block and keeps your other settings.",
            "Remove prompt block",
        )
    };
    gtk::AlertDialog::builder()
        .message(message)
        .detail(format!("{summary}\n\n{}", path.display()))
        .buttons(["Cancel", action])
        .cancel_button(0)
        .default_button(0)
        .modal(true)
        .build()
        .choose(
            Some(&window),
            gtk::gio::Cancellable::NONE,
            glib::clone!(
                #[weak]
                status,
                move |response| {
                    if !matches!(response, Ok(1)) {
                        return;
                    }
                    let message = match crate::prompt::update_bashrc(&path, prompt.as_deref()) {
                        Ok(()) => "Open a fresh Bash session to see the change.".into(),
                        Err(error) => format!("Could not update .bashrc. {error}"),
                    };
                    status.set_text(&message);
                    status.set_visible(true);
                }
            ),
        );
}

fn page(pages: &gtk::Stack, name: &str, title: &str, help: Option<&str>) -> gtk::Box {
    let body = gtk::Box::new(gtk::Orientation::Vertical, 6);
    body.add_css_class("veyl-settings-page");
    let heading = description(title);
    heading.add_css_class("veyl-settings-heading");
    body.append(&heading);
    if let Some(help) = help {
        let label = description(help);
        label.add_css_class("veyl-hint");
        body.append(&label);
    }
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Automatic)
        .child(&body)
        .build();
    pages.add_titled(&scroll, Some(name), title);
    body
}

fn description(text: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.set_xalign(0.0);
    label.set_wrap(true);
    label
}

pub(super) fn append_row(body: &gtk::Box, text: &str, control: &gtk::Widget) {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.add_css_class("veyl-settings-row");
    let label = description(text);
    label.set_hexpand(true);
    control.set_valign(gtk::Align::Center);
    control.update_property(&[Property::Label(text)]);
    row.append(&label);
    row.append(control);
    body.append(&row);
}
