use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use eframe::egui::{self, Align, Color32, Layout, Rect, RichText, Stroke, Ui, pos2, vec2};

use crate::compression::{self, Output, Source};
use crate::size::{Unit, parse_target, pretty_bytes};

const CANVAS: Color32 = Color32::from_rgb(241, 245, 248);
const SURFACE: Color32 = Color32::WHITE;
const INK: Color32 = Color32::from_rgb(23, 40, 55);
const MUTED: Color32 = Color32::from_rgb(74, 94, 110);
const BORDER: Color32 = Color32::from_rgb(217, 226, 233);
const NEUTRAL: Color32 = Color32::from_rgb(245, 248, 250);
const ACCENT: Color32 = Color32::from_rgb(0, 105, 94);
const ACCENT_HOVER: Color32 = Color32::from_rgb(0, 87, 77);
const TINT: Color32 = Color32::from_rgb(233, 247, 242);
const TINT_BORDER: Color32 = Color32::from_rgb(160, 202, 189);
const ERROR: Color32 = Color32::from_rgb(157, 41, 47);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Job {
    Open,
    Compress,
    Save,
}

enum Finished {
    Opened(Source, egui::ColorImage, bool),
    Compressed(Output),
    Saved(PathBuf),
}

struct Preview {
    source: Arc<Source>,
    texture: egui::TextureHandle,
    transparent: bool,
}

pub struct Compressor {
    preview: Option<Preview>,
    amount: String,
    unit: Unit,
    output: Option<Output>,
    saved: Option<PathBuf>,
    error: Option<(Job, String)>,
    pending: Option<(Job, mpsc::Receiver<Result<Finished, String>>)>,
}

impl Compressor {
    pub fn new(ctx: &egui::Context, path: Option<PathBuf>) -> Self {
        configure_theme(ctx);
        let mut app = Self {
            preview: None,
            amount: "500".to_owned(),
            unit: Unit::Kb,
            output: None,
            saved: None,
            error: None,
            pending: None,
        };
        if let Some(path) = path {
            app.open(ctx, path);
        }
        app
    }

    fn busy(&self) -> Option<Job> {
        self.pending.as_ref().map(|(job, _)| *job)
    }

    fn start(
        &mut self,
        ctx: &egui::Context,
        job: Job,
        work: impl FnOnce() -> Result<Finished, String> + Send + 'static,
    ) {
        self.error = None;
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        let thread = std::thread::Builder::new().spawn(move || {
            let _ = sender.send(work());
            ctx.request_repaint();
        });
        match thread {
            Ok(_) => self.pending = Some((job, receiver)),
            Err(error) => self.error = Some((job, format!("无法启动后台任务。{error}"))),
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some((job, receiver)) = &self.pending else {
            return;
        };
        let job = *job;
        let finished = match receiver.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Disconnected) => Err("处理已中断，请重试。".into()),
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(100));
                return;
            }
        };
        self.pending = None;

        match finished {
            Ok(Finished::Opened(source, image, transparent)) => {
                self.preview = Some(Preview {
                    source: Arc::new(source),
                    texture: ctx.load_texture("原图预览", image, egui::TextureOptions::LINEAR),
                    transparent,
                });
                self.output = None;
                self.saved = None;
            }
            Ok(Finished::Compressed(output)) => self.output = Some(output),
            Ok(Finished::Saved(path)) => self.saved = Some(path),
            Err(message) => self.error = Some((job, message)),
        }
    }

    fn open(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.start(ctx, Job::Open, move || {
            let source = Source::open(path)?;
            let thumbnail = source.thumbnail();
            let transparent = thumbnail.pixels().any(|pixel| pixel[3] < 255);
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [thumbnail.width() as usize, thumbnail.height() as usize],
                thumbnail.as_raw(),
            );
            Ok(Finished::Opened(source, image, transparent))
        });
    }

    fn browse(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let mut dialog = rfd::FileDialog::new()
            .set_parent(frame)
            .set_title("选择要压缩的图片")
            .add_filter("图片", &["jpg", "jpeg", "png", "webp"]);
        if let Some(folder) = self
            .preview
            .as_ref()
            .and_then(|preview| preview.source.path.parent())
        {
            dialog = dialog.set_directory(folder);
        }
        if let Some(path) = dialog.pick_file() {
            self.open(ctx, path);
        }
    }

    fn compress(&mut self, ctx: &egui::Context, target: usize) {
        if let Some(preview) = &self.preview {
            let source = Arc::clone(&preview.source);
            self.saved = None;
            self.start(ctx, Job::Compress, move || {
                compression::compress(&source, target).map(Finished::Compressed)
            });
        }
    }

    fn save(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let (Some(preview), Some(output)) = (&self.preview, &self.output) else {
            return;
        };
        let source = &preview.source;
        let extensions = source.format.extensions();
        let mut dialog = rfd::FileDialog::new()
            .set_parent(frame)
            .set_title("另存压缩图片")
            .set_file_name(source.suggested_name())
            .add_filter(source.format.label(), extensions);
        if let Some(folder) = source.path.parent() {
            dialog = dialog.set_directory(folder);
        }
        let Some(mut path) = dialog.save_file() else {
            return;
        };
        let known_extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                extensions
                    .iter()
                    .any(|candidate| candidate.eq_ignore_ascii_case(ext))
            });
        if !known_extension {
            path.set_extension(extensions[0]);
        }

        let bytes = Arc::clone(&output.bytes);
        self.start(ctx, Job::Save, move || {
            compression::save(&path, &bytes)?;
            Ok(Finished::Saved(path))
        });
    }

    fn source_card(&mut self, ui: &mut Ui, width: f32, height: f32, dragging: bool) -> bool {
        card()
            .show(ui, |ui| {
                ui.set_width(width - 42.0);
                ui.set_min_height(height - 42.0);
                let mut browse = ui
                    .horizontal(|ui| {
                        ui.set_height(44.0);
                        ui.label(text("原图", 20.0, INK));
                        self.preview.is_some()
                            && ui
                                .with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.add_enabled(
                                        self.pending.is_none(),
                                        egui::Button::new("更换图片").min_size(vec2(92.0, 44.0)),
                                    )
                                    .on_hover_text("Ctrl+O")
                                    .clicked()
                                })
                                .inner
                    })
                    .inner;
                ui.add_space(8.0);
                browse |= self.drop_area(ui, height - 177.0, dragging);
                ui.add_space(8.0);

                if let Some(preview) = &self.preview {
                    let source = &preview.source;
                    let name = source
                        .path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy();
                    ui.add(egui::Label::new(text(name.as_ref(), 16.0, INK)).truncate())
                        .on_hover_text(source.path.display().to_string());
                    let [width, height] = source.dimensions();
                    ui.label(text(
                        format!(
                            "{}  ·  {}  ·  {width} × {height} px",
                            source.format.label(),
                            pretty_bytes(source.len())
                        ),
                        14.0,
                        MUTED,
                    ))
                    .on_hover_text(format!("{} 字节", source.len()));
                } else if self.error.is_none() {
                    ui.label(text("快捷键 Ctrl+O 可打开图片", 14.0, MUTED));
                }

                if let Some((Job::Open, message)) = &self.error {
                    ui.label(text(message, 14.0, ERROR));
                }
                browse
            })
            .inner
    }

    fn drop_area(&self, ui: &mut Ui, height: f32, dragging: bool) -> bool {
        let (rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
        let show_image = self
            .preview
            .as_ref()
            .filter(|_| !dragging && self.busy() != Some(Job::Open));
        let (fill, stroke) = if dragging {
            (TINT, Stroke::new(2.0, ACCENT))
        } else if show_image.is_some() {
            (NEUTRAL, Stroke::new(1.0, BORDER))
        } else {
            (TINT, Stroke::new(1.0, TINT_BORDER))
        };
        ui.painter()
            .rect(rect, 14.0, fill, stroke, egui::StrokeKind::Inside);

        if let Some(preview) = show_image {
            let image_size = preview.texture.size_vec2();
            let available = rect.shrink(12.0).size();
            let scale = (available.x / image_size.x)
                .min(available.y / image_size.y)
                .min(2.0);
            let image_rect = Rect::from_center_size(rect.center(), image_size * scale);
            if preview.transparent {
                paint_checkerboard(ui, image_rect);
            }
            ui.place(
                image_rect,
                egui::Image::new((preview.texture.id(), image_rect.size())).alt_text("原图预览"),
            );
            return false;
        }

        let mut content = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink(12.0))
                .layout(Layout::top_down(Align::Center)),
        );
        if self.busy() == Some(Job::Open) {
            content.add_space((height - 80.0) * 0.5);
            content.spinner();
            content.label(text("正在读取图片…", 16.0, ACCENT));
            return false;
        }

        content.add_space((height - 204.0) * 0.5);
        image_symbol(&mut content);
        content.add_space(5.0);
        let prompt = if dragging {
            "松开鼠标以加载图片"
        } else {
            "拖拽图片到这里"
        };
        content.label(text(prompt, 22.0, INK));
        content.label(text("支持单张 JPG、PNG 或 WebP", 14.0, MUTED));
        content.add_space(5.0);
        content
            .add(
                egui::Button::new(text("选择图片", 15.0, ACCENT))
                    .fill(SURFACE)
                    .min_size(vec2(116.0, 44.0)),
            )
            .clicked()
    }

    fn settings_card(&mut self, ui: &mut Ui, width: f32, height: f32) -> bool {
        card()
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.set_width(width - 42.0);
                ui.set_min_height(height - 42.0);
                let label = ui.label(text("目标体积", 20.0, INK));
                ui.label(text("为压缩结果设置文件大小上限", 14.0, MUTED));
                ui.add_space(9.0);

                let editing = self.pending.is_none();
                let previous_target = parse_target(&self.amount, self.unit).map(|(bytes, _)| bytes);
                ui.add_enabled_ui(editing, |ui| {
                    ui.horizontal(|ui| {
                        let input_width =
                            (ui.available_width() - 112.0 - 2.0 * ui.spacing().item_spacing.x)
                                .max(64.0);
                        let response = ui
                            .add_sized(
                                [input_width, 44.0],
                                egui::TextEdit::singleline(&mut self.amount)
                                    .font(egui::FontId::proportional(22.0))
                                    .hint_text("500")
                                    .background_color(NEUTRAL)
                                    .desired_width(input_width)
                                    .margin(egui::Margin::symmetric(12, 8)),
                            )
                            .labelled_by(label.id);
                        if response.lost_focus()
                            && let Some((bytes, unit)) = parse_target(&self.amount, self.unit)
                        {
                            self.unit = unit;
                            self.amount = unit.amount(bytes);
                        }
                        let current = parse_target(&self.amount, self.unit);
                        let effective = current.map_or(self.unit, |(_, unit)| unit);
                        for unit in [Unit::Kb, Unit::Mb] {
                            if ui
                                .add(
                                    egui::Button::new(unit.label())
                                        .selected(unit == effective)
                                        .min_size(vec2(56.0, 44.0)),
                                )
                                .clicked()
                            {
                                self.unit = unit;
                                if let Some((bytes, _)) = current {
                                    self.amount = unit.amount(bytes);
                                }
                            }
                        }
                    });

                    if parse_target(&self.amount, self.unit).is_some() {
                        ui.label(text("支持小数，也可直接粘贴 0.5 MB", 13.0, MUTED));
                    } else {
                        ui.label(text("请输入有效体积，例如 200 KB 或 0.5 MB。", 13.0, ERROR));
                    }

                    ui.add_space(12.0);
                    ui.label(text("常用体积", 14.0, INK));
                    let target = parse_target(&self.amount, self.unit).map(|(bytes, _)| bytes);
                    ui.horizontal(|ui| {
                        let preset_width =
                            ((ui.available_width() - 3.0 * ui.spacing().item_spacing.x) / 4.0)
                                .max(44.0);
                        for (label, bytes, unit) in [
                            ("100 KB", 100_000, Unit::Kb),
                            ("200 KB", 200_000, Unit::Kb),
                            ("500 KB", 500_000, Unit::Kb),
                            ("1 MB", 1_000_000, Unit::Mb),
                        ] {
                            if ui
                                .add(
                                    egui::Button::new(text(label, 14.0, INK))
                                        .selected(target == Some(bytes))
                                        .min_size(vec2(preset_width, 44.0)),
                                )
                                .clicked()
                            {
                                self.unit = unit;
                                self.amount = unit.amount(bytes);
                            }
                        }
                    });
                });

                let target = parse_target(&self.amount, self.unit).map(|(bytes, _)| bytes);
                if target != previous_target {
                    self.output = None;
                    self.saved = None;
                    self.error = self.error.take().filter(|(job, _)| *job == Job::Open);
                }

                ui.add_space(14.0);
                ui.separator();
                ui.add_space(5.0);
                ui.label(text("压缩结果", 17.0, INK));
                self.result_box(ui);
                ui.add_space(12.0);

                let enabled = self.pending.is_none() && target.is_some() && self.preview.is_some();
                let action = match (self.busy(), self.output.is_some()) {
                    (Some(Job::Compress), _) => "正在压缩…",
                    (Some(Job::Save), _) => "正在保存…",
                    (_, true) => "另存图片",
                    _ => "开始压缩",
                };
                let clicked = primary_button(ui, action, enabled).clicked();

                match (&self.error, &self.saved) {
                    (Some((Job::Compress | Job::Save, message)), _) => {
                        ui.label(text(message, 14.0, ERROR));
                    }
                    (_, Some(path)) => {
                        let message = format!("已保存到 {}", path.display());
                        ui.add(egui::Label::new(text(&message, 13.0, ACCENT)).truncate())
                            .on_hover_text(message);
                    }
                    _ => {}
                }
                clicked
            })
            .inner
    }

    fn result_box(&self, ui: &mut Ui) {
        let available = ui.available_width();
        let has_output = self.output.is_some() && self.preview.is_some();
        egui::Frame::new()
            .inner_margin(12)
            .corner_radius(12)
            .fill(if has_output { TINT } else { NEUTRAL })
            .show(ui, |ui| {
                ui.set_width(available - 24.0);
                ui.set_min_height(76.0);
                if let (Some(output), Some(preview)) = (&self.output, &self.preview) {
                    let bytes = output.bytes.len();
                    let size = preview.source.len();
                    ui.horizontal(|ui| {
                        ui.label(text(pretty_bytes(bytes), 27.0, ACCENT))
                            .on_hover_text(format!("{bytes} 字节"));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let status = if size == bytes {
                                "原图已达标".into()
                            } else {
                                format!("减少 {:.1}%", (1.0 - bytes as f64 / size as f64) * 100.0)
                            };
                            ui.label(text(status, 14.0, ACCENT));
                        });
                    });
                    let [width, height] = output.dimensions;
                    ui.label(text(
                        format!(
                            "{}  ·  {width} × {height} px",
                            preview.source.format.label()
                        ),
                        14.0,
                        MUTED,
                    ));
                } else {
                    ui.add_space(24.0);
                    if self.busy() == Some(Job::Compress) {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(text("正在试算合适的画质和尺寸", 14.0, MUTED));
                        });
                    } else {
                        ui.label(text("压缩后显示体积与尺寸", 14.0, MUTED));
                    }
                }
            });
    }

    fn interface(&mut self, ctx: &egui::Context, dragging: bool) -> (bool, bool) {
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(CANVAS).inner_margin(28))
            .show(ctx, |ui| {
                header(ui);
                ui.add_space(18.0);

                let height = ui.available_height().clamp(466.0, 680.0);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let width = ui.available_width().max(280.0);
                        if width >= 792.0 {
                            ui.spacing_mut().item_spacing.x = 16.0;
                            let left = (width - 16.0) * 0.55;
                            let right = width - 16.0 - left;
                            ui.horizontal_top(|ui| {
                                let column = Layout::top_down(Align::Min);
                                let browse = ui
                                    .allocate_ui_with_layout(vec2(left, height), column, |ui| {
                                        self.source_card(ui, left, height, dragging)
                                    })
                                    .inner;
                                let action = ui
                                    .allocate_ui_with_layout(vec2(right, height), column, |ui| {
                                        self.settings_card(ui, right, height)
                                    })
                                    .inner;
                                (browse, action)
                            })
                            .inner
                        } else {
                            let browse = self.source_card(ui, width, 420.0, dragging);
                            ui.add_space(10.0);
                            let action = self.settings_card(ui, width, 466.0);
                            (browse, action)
                        }
                    })
                    .inner
            })
            .inner
    }

    fn dropped_files(&mut self, ctx: &egui::Context) -> bool {
        if self.pending.is_some() {
            return false;
        }
        let (dragging, dropped) = ctx.input(|input| {
            (
                !input.raw.hovered_files.is_empty(),
                input.raw.dropped_files.clone(),
            )
        });
        match dropped.as_slice() {
            [] => {}
            [file] => {
                if let Some(path) = &file.path {
                    self.open(ctx, path.clone());
                } else {
                    self.error = Some((Job::Open, "请从文件资源管理器拖入一张图片。".into()));
                }
            }
            _ => self.error = Some((Job::Open, "请一次拖入一张图片。".into())),
        }
        dragging
    }
}

impl eframe::App for Compressor {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.poll(ctx);
        let dragging = self.dropped_files(ctx);
        let key_open =
            ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::O));
        let (browse, action) = self.interface(ctx, dragging);
        if self.pending.is_some() {
            return;
        }
        if browse || key_open {
            self.browse(ctx, frame);
        } else if action {
            if self.output.is_some() {
                self.save(ctx, frame);
            } else if let Some((target, _)) = parse_target(&self.amount, self.unit) {
                self.compress(ctx, target);
            }
        }
    }
}

fn configure_theme(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let windows = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    for path in [
        windows.join("Fonts/msyh.ttc"),
        windows.join("Fonts/Deng.ttf"),
        windows.join("Fonts/simsun.ttc"),
        PathBuf::from("/System/Library/Fonts/PingFang.ttc"),
        PathBuf::from("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"),
    ] {
        if let Ok(bytes) = std::fs::read(path) {
            fonts.font_data.insert(
                "system-cjk".into(),
                Arc::new(egui::FontData::from_owned(bytes)),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "system-cjk".into());
            break;
        }
    }
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Light);
    let mut style = (*ctx.style_of(egui::Theme::Light)).clone();
    style.spacing.item_spacing = vec2(8.0, 5.0);
    style.spacing.button_padding = vec2(10.0, 6.0);
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(15.0));
    let mut visuals = egui::Visuals::light();
    visuals.override_text_color = Some(INK);
    visuals.extreme_bg_color = NEUTRAL;
    visuals.selection.bg_fill = TINT;
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.inactive.weak_bg_fill = NEUTRAL;
    visuals.widgets.inactive.bg_fill = NEUTRAL;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER);
    visuals.widgets.hovered.weak_bg_fill = TINT;
    visuals.widgets.hovered.bg_fill = TINT;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    visuals.widgets.active.bg_stroke = Stroke::new(2.0, ACCENT);
    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
    ] {
        widget.corner_radius = 9.into();
        widget.expansion = 0.0;
    }
    style.visuals = visuals;
    ctx.set_style_of(egui::Theme::Light, style);
}

fn card() -> egui::Frame {
    egui::Frame::new()
        .inner_margin(20)
        .fill(SURFACE)
        .corner_radius(17)
        .stroke(Stroke::new(1.0, BORDER))
}

fn text(value: impl Into<String>, size: f32, color: Color32) -> RichText {
    RichText::new(value).size(size).color(color)
}

fn primary_button(ui: &mut Ui, label: &str, enabled: bool) -> egui::Response {
    ui.scope(|ui| {
        if enabled {
            let widgets = &mut ui.visuals_mut().widgets;
            widgets.inactive.weak_bg_fill = ACCENT;
            widgets.hovered.weak_bg_fill = ACCENT_HOVER;
            widgets.active.weak_bg_fill = ACCENT_HOVER;
            widgets.inactive.bg_stroke = Stroke::NONE;
            widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT_HOVER);
            widgets.active.bg_stroke = Stroke::new(2.0, INK);
        }
        let label = text(label, 16.0, if enabled { SURFACE } else { MUTED });
        ui.add_enabled_ui(enabled, |ui| {
            ui.add_sized([ui.available_width(), 46.0], egui::Button::new(label))
        })
        .inner
    })
    .inner
}

fn header(ui: &mut Ui) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(50.0, 50.0), egui::Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(rect, 13.0, ACCENT);
        let c = rect.center();
        let stroke = Stroke::new(2.0, SURFACE);
        for direction in [-1.0, 1.0] {
            let point = |x: f32, y: f32| c + vec2(direction * x, direction * y);
            painter.line_segment([point(12.0, 12.0), point(3.0, 3.0)], stroke);
            painter.add(egui::Shape::line(
                vec![point(10.0, 3.0), point(3.0, 3.0), point(3.0, 10.0)],
                stroke,
            ));
        }
        ui.add_space(5.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(text("图片压缩", 30.0, INK).strong());
            ui.label(text("本机处理，压缩后另存", 14.0, MUTED));
        });
    });
}

fn image_symbol(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(50.0, 50.0), egui::Sense::hover());
    let painter = ui.painter();
    let center = rect.center();
    let stroke = Stroke::new(1.8, ACCENT);
    painter.rect_filled(rect, 13.0, SURFACE);
    painter.rect_stroke(
        Rect::from_center_size(center, vec2(24.0, 22.0)),
        4.0,
        stroke,
        egui::StrokeKind::Inside,
    );
    painter.circle_filled(center + vec2(-4.5, -4.5), 1.5, ACCENT);
    painter.add(egui::Shape::line(
        vec![
            center + vec2(-10.0, 6.0),
            center + vec2(-4.0, 0.0),
            center + vec2(0.0, 4.0),
            center + vec2(5.0, -1.0),
            center + vec2(10.0, 4.0),
        ],
        stroke,
    ));
}

fn paint_checkerboard(ui: &Ui, rect: Rect) {
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(rect, 0.0, SURFACE);
    let square = 14.0;
    let columns = (rect.width() / square).ceil() as usize;
    let rows = (rect.height() / square).ceil() as usize;
    for row in 0..rows {
        for column in (row % 2..columns).step_by(2) {
            let start = pos2(
                rect.left() + column as f32 * square,
                rect.top() + row as f32 * square,
            );
            painter.rect_filled(
                Rect::from_min_size(start, vec2(square, square)),
                0.0,
                BORDER,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_settings_at_wide_and_narrow_window_sizes() {
        let ctx = egui::Context::default();
        let mut app = Compressor::new(&ctx, None);
        for size in [[1000.0, 664.0], [848.0, 520.0], [560.0, 520.0]] {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(size[0], size[1]),
                )),
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| {
                assert_eq!(app.interface(ctx, false), (false, false))
            });
            assert!(!output.shapes.is_empty());
        }
    }

    #[test]
    fn a_dropped_path_loads_the_original_and_its_preview() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("拖拽测试.png");
        image::RgbaImage::from_pixel(32, 24, image::Rgba([26, 90, 75, 120]))
            .save(&path)
            .unwrap();

        let ctx = egui::Context::default();
        let mut app = Compressor::new(&ctx, None);
        let input = egui::RawInput {
            dropped_files: vec![egui::DroppedFile {
                path: Some(path.clone()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| {
            app.dropped_files(ctx);
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while app.pending.is_some() && std::time::Instant::now() < deadline {
            app.poll(&ctx);
            std::thread::sleep(Duration::from_millis(5));
        }

        let preview = app.preview.unwrap();
        assert_eq!(preview.source.path, path);
        assert_eq!(preview.texture.size(), [32, 24]);
        assert!(preview.transparent);
    }
}
