use dracoguidelogviewer::{Record, read_records, doubles, floats, jpeg};
use eframe::egui;
use dracoguidelogviewer::guiding::{self, Sample, Phase};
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
    end: u64,
    tab: usize,
    generation: u64,
    hide_invalid: bool,
    scale: f64,
    rms_channel: usize,
    rms_phase: usize,
    rms_window: u64,
    rms_pixels: bool,
    correction_arcsec: bool,
    rms_start: f64,
    rms_end: f64,
    phases: Vec<Vec<Phase>>,
}

impl Viewer {
    fn load(&mut self, folder: PathBuf) -> io::Result<()> {
        let records = read_records(&folder.join("storage"))?;
        let images = if folder.join("img").exists() {
            read_records(&folder.join("img"))?.into_iter().filter(|r| jpeg(r).is_some()).collect()
        } else { Vec::new() };
        // Split the clock into clusters at gaps greater than one day.
        // Keep the densest telemetry cluster for display; export retains every record.
        let mut times: Vec<u64> = records.iter().filter(|r| (0x3a..=0x3e).contains(&r.kind)).map(|r| r.timestamp).collect();
        if times.is_empty() { times.extend(records.iter().chain(images.iter()).map(|r| r.timestamp)); }
        times.sort_unstable();
        let mut best = &times[..0];
        for group in times.chunk_by(|a,b| b.saturating_sub(*a) <= 86_400_000) {
            if group.len() >= best.len() { best = group; }
        }
        self.origin = best.first().copied().unwrap_or(0);
        self.end = best.last().copied().unwrap_or(0);
        self.generation += 1;
        self.hide_invalid = true;
        self.records = records;
        if self.scale <= 0.0 { self.scale = 1.212; }
        self.rms_window = 60;
        self.rms_phase = 0;
        self.rms_start = 0.0;
        self.rms_end = (self.end-self.origin) as f64/1000.0;
        self.phases = (0x3a..=0x3c).map(|kind| {
            let samples = self.records.iter().filter(|r| r.kind == kind && self.in_session(r)).map(|r| {
                let v = Self::star(r);
                Sample { time: r.timestamp, x: v.as_ref().map_or(-1.0,|v|v[0]), y: v.as_ref().map_or(-1.0,|v|v[1]) }
            }).collect();
            guiding::phases(samples,2500,5.0,30)
        }).collect();
        self.images = images;
        self.folder = Some(folder);
        self.selected = self.images.iter().position(|r| self.in_session(r)).unwrap_or(0);
        self.texture = None;
        self.status = format!("{} records · {} frames · {} records outside displayed time cluster", self.records.len(), self.images.len(), self.records.iter().filter(|r| !self.in_session(r)).count());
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
            let names: &[&str] = match kind {
                0x3a..=0x3c => &["centroid_x_candidate","centroid_y_candidate","flux_candidate","snr_candidate","peak_candidate","size_candidate"],
                0x3d => &["axis_a_position_candidate","axis_b_position_candidate","axis_a_base_rate_candidate","axis_b_base_rate_candidate","axis_a_correction_candidate","axis_b_correction_candidate","axis_a_target_rate_candidate","axis_b_target_rate_candidate"],
                _ => &["axis_a_position_candidate","axis_b_position_candidate","rotator_rate_candidate","rotator_correction_candidate","rotator_target_rate_candidate","rotator_position_candidate"],
            };
            for name in names { write!(out,",{name}")?; }
            writeln!(out)?;
            for r in self.records.iter().filter(|r| r.kind == kind) {
                let v = if kind <= 0x3c { floats(r) } else { doubles(r) };
                if v.len() != count { continue; }
                write!(out, "{},{}", r.timestamp, timestamp(r.timestamp))?;
                for x in v { write!(out,",{x}")?; }
                writeln!(out)?;
            }
        }
        let mut out = fs::File::create(folder.join("estimated_centroid_errors.csv"))?;
        writeln!(out,"channel,phase,timestamp_ms,local_time,dx_px,dy_px,dx_arcsec,dy_arcsec,reference_x_px,reference_y_px,scale_arcsec_per_px")?;
        for (channel,phases) in self.phases.iter().enumerate() {
            for (i,p) in phases.iter().enumerate() {
                for sample in &p.samples {
                    let e = guiding::error(sample,p,[1.0,1.0]);
                    writeln!(out,"{},{},{},{},{},{},{},{},{},{},{}",channel+1,i+1,sample.time,timestamp(sample.time),e[0],e[1],e[0]*self.scale,e[1]*self.scale,p.reference[0],p.reference[1],self.scale)?;
                }
            }
        }
        Ok(())
    }

    fn seconds(&self, r: &Record) -> f64 { (r.timestamp as f64 - self.origin as f64)/1000.0 }

    fn in_session(&self, r: &Record) -> bool {
        r.timestamp >= self.origin && r.timestamp <= self.end
    }

    fn star(r: &Record) -> Option<Vec<f64>> {
        let v = floats(r);
        (v.len() == 6 && v.iter().all(|x| x.is_finite()) && v[0] >= 0.0 && v[1] >= 0.0).then_some(v)
    }

    fn nearest_star(&self, kind: u16, time: u64) -> Option<(&Record, Vec<f64>)> {
        let r = self.records.iter().filter(|r| r.kind == kind && self.in_session(r))
            .min_by_key(|r| r.timestamp.abs_diff(time))?;
        if r.timestamp.abs_diff(time) > 1000 { return None; }
        Some((r, Self::star(r)?))
    }

    fn series(&self, kind: u16, field: usize) -> PlotPoints<'static> {
        self.records.iter().filter(|r| r.kind == kind && self.in_session(r)).filter_map(|r| {
            if self.hide_invalid && kind <= 0x3c && Self::star(r).is_none() { return None; }
            let values = if kind <= 0x3c { floats(r) } else { doubles(r) };
            let mut value = *values.get(field)?;
            if self.correction_arcsec && kind == 0x3d && (field == 4 || field == 5) { value *= 3600.0; }
            value.is_finite().then_some([self.seconds(r), value])
        }).collect::<Vec<_>>().into()
    }

    fn rms_view(&mut self, ui: &mut egui::Ui) {
        ui.heading("Estimated guiding RMS");
        ui.small("Centroid scatter relative to each phase median, not firmware lock error or RA/DEC. Pixel scale is provisional.");
        ui.horizontal_wrapped(|ui| {
            ui.label("Star channel:");
            for (i,name) in ["A (0x3A)","B (0x3B)","C (0x3C)"].iter().enumerate() {
                if ui.selectable_value(&mut self.rms_channel,i,*name).changed() { self.rms_phase = 0; }
            }
            ui.checkbox(&mut self.rms_pixels,"Show pixels");
            ui.label("arcsec/px");
            ui.add(egui::DragValue::new(&mut self.scale).speed(0.001_f64).range(0.01_f64..=100.0_f64).max_decimals(4));
            if ui.button("Reset scale").clicked() { self.scale = 1.212; }
        });
        let Some(phases) = self.phases.get(self.rms_channel) else { return; };
        if phases.is_empty() { ui.label("No phases with at least 30 valid samples."); return; }
        self.rms_phase = self.rms_phase.min(phases.len());
        egui::ComboBox::from_id_salt("rms_phase").selected_text(if self.rms_phase == 0 {"All phases".to_owned()} else {format!("Phase {}",self.rms_phase)}).show_ui(ui,|ui| {
            ui.selectable_value(&mut self.rms_phase,0,"All phases");
            for (i,p) in phases.iter().enumerate() {
                ui.selectable_value(&mut self.rms_phase,i+1,format!("{}: {} · {} samples",i+1,timestamp(p.samples[0].time),p.samples.len()));
            }
        });
        let duration = (self.end-self.origin) as f64/1000.0;
        ui.horizontal_wrapped(|ui| {
            ui.label("Statistics range (seconds):");
            ui.add(egui::DragValue::new(&mut self.rms_start).range(0.0_f64..=duration).speed(1.0_f64));
            ui.add(egui::DragValue::new(&mut self.rms_end).range(0.0_f64..=duration).speed(1.0_f64));
            if ui.button("Full range").clicked() { self.rms_start=0.0; self.rms_end=duration; }
        });
        ui.horizontal(|ui| {
            ui.label("Rolling window:");
            for n in [30,60,120] { ui.selectable_value(&mut self.rms_window,n,format!("{n}s")); }
        });
        let selected = if self.rms_phase == 0 { &phases[..] } else { &phases[self.rms_phase-1..self.rms_phase] };
        let scale = if self.rms_pixels {1.0} else {self.scale};
        let unit = if self.rms_pixels {"px"} else {"arcsec"};
        let lo = self.rms_start.min(self.rms_end);
        let hi = self.rms_start.max(self.rms_end);
        let bounds = [self.origin.saturating_add((lo*1000.0).round() as u64),self.origin.saturating_add((hi*1000.0).round() as u64)];
        let stats = guiding::rms(selected,[scale;2],bounds);
        if stats.count > 0 {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(egui::Color32::LIGHT_BLUE,format!("X RMS: {:.3} {unit}",stats.x));
                ui.colored_label(egui::Color32::LIGHT_RED,format!("Y RMS: {:.3} {unit}",stats.y));
                ui.strong(format!("Total RMS: {:.3} {unit}",stats.total));
                ui.label(format!("{} samples",stats.count));
            });
        } else { ui.label("No samples in selected statistics range."); }
        ui.small(format!("{} eligible phases · split on invalid samples, gaps > 2.5 s or jumps > 5 px · minimum 30 samples",phases.len()));
        let height = (ui.available_height()/2.0-32.0).max(140.0);
        let time = |t:u64| (t as f64-self.origin as f64)/1000.0;
        let marker = self.images.get(self.selected).filter(|r|self.in_session(r)).map(|r|time(r.timestamp));
        let group = egui::Id::new(("rms_time",self.generation,self.rms_channel,self.rms_phase));
        let colors = [egui::Color32::LIGHT_BLUE,egui::Color32::LIGHT_RED,egui::Color32::LIGHT_GREEN];
        egui::ScrollArea::vertical().show(ui,|ui| {
            ui.label(format!("Centroid displacement ({unit})"));
            Plot::new(("rms_error",self.generation,self.rms_channel,self.rms_phase,self.rms_pixels)).height(height).legend(Default::default()).link_axis(group,[true,false]).show(ui,|p| {
                for phase in selected {
                    for axis in 0..2 {
                        let points: Vec<[f64;2]> = phase.samples.iter().map(|s|[time(s.time),guiding::error(s,phase,[scale;2])[axis]]).collect();
                        let name = if axis==0 {"X displacement"} else {"Y displacement"};
                        p.line(Line::new(points).name(name).color(colors[axis]));
                    }
                }
                p.vline(VLine::new(lo).name("Stats start"));
                p.vline(VLine::new(hi).name("Stats end"));
                if let Some(x)=marker { p.vline(VLine::new(x).name("Selected image")); }
            });
            ui.label(format!("Trailing {} s RMS ({unit}; partial windows included)",self.rms_window));
            Plot::new(("rms_rolling",self.generation,self.rms_channel,self.rms_phase,self.rms_pixels)).height(height).legend(Default::default()).link_axis(group,[true,false]).show(ui,|p| {
                for phase in selected {
                    let values = guiding::rolling(phase,[scale;2],self.rms_window*1000);
                    for axis in 0..3 {
                        let points: Vec<[f64;2]> = values.iter().map(|(t,r)|[time(*t),match axis {0=>r.x,1=>r.y,_=>r.total}]).collect();
                        p.line(Line::new(points).name(["X RMS","Y RMS","Total RMS"][axis]).color(colors[axis]));
                    }
                }
                if let Some(x)=marker { p.vline(VLine::new(x).name("Selected image")); }
            });
            ui.small("Time in seconds from session start. Statistics bounds do not change the phase reference. Zoom and pan plots independently of the statistics range.");
        });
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
                let response = ui.image((tex.id(),tex.size_vec2()*scale));
                let size = tex.size_vec2();
                for (kind, color) in [(0x3a,egui::Color32::LIGHT_BLUE),(0x3b,egui::Color32::LIGHT_GREEN),(0x3c,egui::Color32::YELLOW)] {
                    if let Some((sample,v)) = self.nearest_star(kind,r.timestamp) {
                        if v[0] < size.x as f64 && v[1] < size.y as f64 {
                            let pos = response.rect.min + egui::vec2(v[0] as f32 / size.x * response.rect.width(), v[1] as f32 / size.y * response.rect.height());
                            ui.painter().circle_stroke(pos,6.0,egui::Stroke::new(1.5_f32,color));
                            ui.painter().text(pos+egui::vec2(8.0,-8.0),egui::Align2::LEFT_BOTTOM,format!("0x{kind:02X}"),egui::FontId::monospace(11.0),color);
                        }
                        ui.colored_label(color,format!("Star channel 0x{kind:02X}: X {:.2}, Y {:.2} | Δt {} ms",v[0],v[1],sample.timestamp.abs_diff(r.timestamp)));
                        ui.label(format!("Flux {:.1} · SNR {:.1} · Peak {:.0} · Size {:.2} (candidate fields)",v[2],v[3],v[4],v[5]));
                    }
                }
                ui.small("Experimental overlay: nearest valid sample within 1 s; camera coordinate mapping unverified.");
                if !self.in_session(r) { ui.small("Frame outside displayed telemetry time cluster."); }
            } else { ui.label("JPEG decoding failed."); }
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("Draco Guide Log Viewer");
            ui.label("Experimental decoding: axis identities and physical units are unverified.");
            if self.records.is_empty() { ui.label("Open a storageNNNN folder to begin."); return; }
            ui.label(format!("Session start: {}",timestamp(self.origin)));
            ui.horizontal_wrapped(|ui| {
                for (i,name) in ["Guiding","Star quality","Mount","Rotator","Estimated RMS"].iter().enumerate() {
                    ui.selectable_value(&mut self.tab,i,*name);
                }
                ui.checkbox(&mut self.hide_invalid,"Hide invalid star samples");
                if self.tab == 0 { ui.checkbox(&mut self.correction_arcsec,"Corrections in arcsec/s (assumes deg/s)"); }
            });
            let invalid = self.records.iter().filter(|r| (0x3a..=0x3c).contains(&r.kind) && self.in_session(r) && Self::star(r).is_none()).count();
            ui.small(format!("{invalid} invalid star samples in displayed cluster · end {}",timestamp(self.end)));
            if self.tab == 4 { self.rms_view(ui); return; }
            type Series = (u16,usize,&'static str);
            let stars = |field| vec![(0x3a,field,"Star channel A (0x3A)"),(0x3b,field,"Star channel B (0x3B)"),(0x3c,field,"Star channel C (0x3C)")];
            let plots: Vec<(&str,Vec<Series>)> = match self.tab {
                1 => vec![("Candidate flux",stars(2)),("Candidate SNR",stars(3)),("Peak intensity (raw)",stars(4)),("Candidate star size (px)",stars(5))],
                2 => vec![("Candidate mount position (raw)",vec![(0x3d,0,"Azimuth?"),(0x3d,1,"Altitude?")]),("Candidate model rates (raw)",vec![(0x3d,2,"Axis A model"),(0x3d,3,"Axis B model")]),("Candidate target rates (raw)",vec![(0x3d,6,"Axis A target"),(0x3d,7,"Axis B target")])],
                3 => vec![("Candidate rotator position (raw)",vec![(0x3e,5,"Rotator position?")]),("Candidate rotator rates (raw)",vec![(0x3e,2,"Model"),(0x3e,3,"Correction"),(0x3e,4,"Target")])],
                _ => vec![(if self.correction_arcsec {"Candidate guiding corrections (arcsec/s, provisional)"} else {"Candidate guiding corrections (raw)"},vec![(0x3d,4,"Azimuth? (field 5)"),(0x3d,5,"Altitude? (field 6)")]),("Star centroid X (candidate px)",stars(0)),("Star centroid Y (candidate px)",stars(1))],
            };
            let height = (ui.available_height()/plots.len() as f32 - 30.0).max(140.0);
            egui::ScrollArea::vertical().show(ui,|ui| {
                for (title,series) in plots {
                    ui.label(title);
                    Plot::new((self.generation,title)).height(height).legend(Default::default()).link_axis(egui::Id::new(("time",self.generation)),[true,false]).show(ui, |p| {
                        for (kind,field,name) in series {
                            p.line(Line::new(self.series(kind,field)).name(name));
                        }
                        if let Some(r) = self.images.get(self.selected).filter(|r| self.in_session(r)) {
                            p.vline(VLine::new(self.seconds(r)).name("Selected image"));
                        }
                    });
                }
            });
            ui.label("Horizontal axis: seconds since displayed time cluster start. Scroll to zoom; drag to pan.");
        });
    }
}

fn main() -> eframe::Result<()> {
    eframe::run_native("Draco Guide Log Viewer", eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1200.0,850.0]),
        ..Default::default()
    }, Box::new(|_| Ok(Box::new(Viewer::default()))))
}
