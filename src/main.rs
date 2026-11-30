use dracoguidelogviewer::{Record, read_records, doubles, floats, jpeg};
use eframe::egui;
use egui_plot::{Plot, Line, PlotPoints, VLine};
use std::{path::{Path, PathBuf}, fs, io::{self, Write}};
use chrono::{DateTime, Utc, Local};

fn timestamp(ms: u64) -> String {
    DateTime::<Utc>::from_timestamp_millis(ms as i64)
        .map(|t| t.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S%.3f").to_string())
        .unwrap_or_else(|| ms.to_string())
}

#[derive(Default)]
struct Viewer {
    folder: Option<PathBuf>,
    records: Vec<Record>,
    images: Vec<Record>,
    selected: usize,
    texture: Option<egui::TextureHandle>,
    status: String,
    origin: u64,
}

impl Viewer {
    fn load(&mut self, folder: PathBuf) -> io::Result<()> {
        let records = read_records(&folder.join("storage"))?;
        let images = if folder.join("img").exists() {
            read_records(&folder.join("img"))?.into_iter().filter(|r| jpeg(r).is_some()).collect()
        } else { Vec::new() };
        self.origin = records.iter().chain(images.iter()).map(|r| r.timestamp).min().unwrap_or(0);
        self.records = records;
        self.images = images;
        self.folder = Some(folder);
        self.selected = 0;
        self.texture = None;
        self.status = format!("{} telemetry records · {} JPEG frames", self.records.len(), self.images.len());
        Ok(())
    }

    fn export(&self, folder: &Path) -> io::Result<()> {
        fs::create_dir_all(folder.join("images"))?;
        let mut index = fs::File::create(folder.join("image_index.csv"))?;
        writeln!(index, "index,timestamp_ms,local_time,filename")?;
        for (i, r) in self.images.iter().enumerate() {
            if let Some(data) = jpeg(r) {
                let name = format!("{:04}_{}.jpg", i+1, r.timestamp);
                fs::write(folder.join("images").join(&name), data)?;
                writeln!(index, "{},{},{},{}", i+1, r.timestamp, timestamp(r.timestamp), name)?;
            }
        }
        for kind in [0x3a,0x3b,0x3c,0x3d,0x3e] {
            let mut out = fs::File::create(folder.join(format!("type_{kind:02x}.csv")))?;
            let count = if kind == 0x3d {8} else {6};
            write!(out, "timestamp_ms,local_time")?;
            for i in 1..=count { write!(out,",field_{i}")?; }
            writeln!(out)?;
            for r in self.records.iter().filter(|r| r.kind == kind) {
                let v = if kind <= 0x3c { floats(r) } else { doubles(r) };
                if v.len() != count { continue; }
                write!(out, "{},{}", r.timestamp, timestamp(r.timestamp))?;
                for x in v { write!(out,",{x}")?; }
                writeln!(out)?;
            }
        }
        Ok(())
    }

    fn seconds(&self, r: &Record) -> f64 { (r.timestamp as f64 - self.origin as f64)/1000.0 }

    fn series(&self, kind: u16, field: usize) -> PlotPoints<'static> {
        self.records.iter().filter(|r| r.kind == kind).filter_map(|r| {
            let values = if kind <= 0x3c { floats(r) } else { doubles(r) };
            let value = *values.get(field)?;
            value.is_finite().then_some([self.seconds(r), value])
        }).collect::<Vec<_>>().into()
    }
}

impl eframe::App for Viewer {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Open session folder").clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        if let Err(e) = self.load(p) { self.status = e.to_string(); }
                    }
                }
                if ui.add_enabled(self.folder.is_some(), egui::Button::new("Export CSV + JPEG")).clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        self.status = match self.export(&p) {
                            Ok(()) => format!("Exported to {}", p.display()),
                            Err(e) => e.to_string(),
                        };
                    }
                }
                ui.label(&self.status);
            });
        });
        egui::SidePanel::right("images").resizable(true).default_width(360.0).show(ctx, |ui| {
            ui.heading("Guide images");
            if self.images.is_empty() { ui.label("No image records loaded."); return; }
            let old = self.selected;
            ui.horizontal(|ui| {
                if ui.button("Previous").clicked() { self.selected = self.selected.saturating_sub(1); }
                if ui.button("Next").clicked() { self.selected = (self.selected+1).min(self.images.len()-1); }
            });
            ui.add(egui::Slider::new(&mut self.selected, 0..=self.images.len()-1).text("Frame"));
            let r = &self.images[self.selected];
            ui.label(timestamp(r.timestamp));
            if old != self.selected { self.texture = None; }
            if self.texture.is_none() {
                if let Some(decoded) = jpeg(r).and_then(|b| image::load_from_memory_with_format(b,image::ImageFormat::Jpeg).ok()) {
                    let rgba = decoded.to_rgba8();
                    let size = [rgba.width() as usize, rgba.height() as usize];
                    self.texture = Some(ctx.load_texture("guide_frame", egui::ColorImage::from_rgba_unmultiplied(size,rgba.as_raw()), Default::default()));
                }
            }
            if let Some(tex) = &self.texture {
                let scale = (ui.available_width()/tex.size_vec2().x).min(1.0);
                ui.image((tex.id(),tex.size_vec2()*scale));
            } else { ui.label("JPEG decoding failed."); }
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("Draco Guide Log Viewer");
            ui.label("Experimental decoding: axis identities and physical units are unverified.");
            if self.records.is_empty() { ui.label("Open a storageNNNN folder to begin."); return; }
            ui.label(format!("Session start: {}",timestamp(self.origin)));
            let height = (ui.available_height()/3.0 - 25.0).max(100.0);
            ui.label("Candidate guiding corrections (raw)");
            Plot::new("corrections").height(height).legend(Default::default()).link_axis("time", [true,false]).show(ui, |p| {
                p.line(Line::new(self.series(0x3d,4)).name("Axis A / field 5"));
                p.line(Line::new(self.series(0x3d,5)).name("Axis B / field 6"));
                if let Some(r) = self.images.get(self.selected) { p.vline(VLine::new(self.seconds(r)).name("Selected image")); }
            });
            for (field,title) in [(0,"Star X (candidate pixels)"),(1,"Star Y (candidate pixels)")] {
                ui.label(title);
                Plot::new(title).height(height).legend(Default::default()).link_axis("time",[true,false]).show(ui, |p| {
                    for kind in [0x3a,0x3b,0x3c] {
                        p.line(Line::new(self.series(kind,field)).name(format!("0x{kind:02X}")));
                    }
                    if let Some(r) = self.images.get(self.selected) { p.vline(VLine::new(self.seconds(r)).name("Selected image")); }
                });
            }
            ui.label("Horizontal axis: seconds since first record. Scroll to zoom; drag to pan.");
        });
    }
}

fn main() -> eframe::Result<()> {
    eframe::run_native("Draco Guide Log Viewer", eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1200.0,850.0]),
        ..Default::default()
    }, Box::new(|_| Ok(Box::new(Viewer::default()))))
}
