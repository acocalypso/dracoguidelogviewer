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
    hide_total_error: bool,
    correction_arcsec: bool,
    rms_start: f64,
    rms_end: f64,
    phases: Vec<Vec<Phase>>,
    star_kinds: Vec<u16>,
    candidate_kinds: Vec<u16>,
    inventory: Vec<(u16,usize,usize)>,
    clicked_time: Option<u64>,
    light_theme: bool,
    hide_overlay: bool,
    hide_labels: bool,
    active_overlay_only: bool,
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
        self.tab = 5;
        self.hide_invalid = true;
        self.records = records;
        if self.scale <= 0.0 { self.scale = 1.212; }
        self.rms_window = 60;
        self.rms_phase = 0;
        self.rms_start = 0.0;
        self.rms_end = (self.end-self.origin) as f64/1000.0;
        self.clicked_time = None;
        let mut inventory = std::collections::BTreeMap::new();
        for r in &self.records { *inventory.entry((r.kind,r.payload.len())).or_insert(0usize) += 1; }
        self.inventory = inventory.into_iter().map(|((k,l),n)|(k,l,n)).collect();
        self.star_kinds = (0x3a..=0x3c).filter(|&k| self.records.iter().any(|r|r.kind==k && r.payload.len()==24)).collect();
        self.candidate_kinds = self.inventory.iter().filter_map(|&(k,l,_)| {
            if l==24 && !matches!(k,0x38|0x3a..=0x3e|0x44) && self.records.iter().any(|r| r.kind==k && self.in_session(r) && Self::star(r).is_some()) {Some(k)} else {None}
        }).collect();
        self.candidate_kinds.sort_unstable();
        self.candidate_kinds.dedup();
        self.rebuild_phases();
        self.images = images;
        self.images.sort_by_key(|r|r.timestamp);
        self.folder = Some(folder);
        self.selected = self.images.iter().position(|r| self.in_session(r)).unwrap_or(0);
        self.texture = None;
        self.status = format!("{} records · {} frames · {} records outside displayed time cluster", self.records.len(), self.images.len(), self.records.iter().filter(|r| !self.in_session(r)).count());
        Ok(())
    }

    fn rebuild_phases(&mut self) {
        self.rms_channel=0;
        self.rms_phase=0;
        self.phases = self.star_kinds.iter().copied().map(|kind| {
            let samples = self.records.iter().filter(|r| r.kind == kind && self.in_session(r)).map(|r| {
                let v = Self::star(r);
                Sample { time: r.timestamp, x: v.as_ref().map_or(-1.0,|v|v[0]), y: v.as_ref().map_or(-1.0,|v|v[1]) }
            }).collect();
            guiding::phases(samples,2500,5.0,30)
        }).collect();

    }

    fn select_frame_at(&mut self, seconds: f64) {
        if !seconds.is_finite() || seconds < 0.0 { return; }
        let target = self.origin.saturating_add((seconds*1000.0).round() as u64);
        if let Some((index,_)) = self.images.iter().enumerate().filter(|(_,r)|self.in_session(r)).min_by_key(|(_,r)|r.timestamp.abs_diff(target)) {
            self.clicked_time = Some(target);
            if index != self.selected { self.selected=index; self.texture=None; }
        }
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
        for kind in self.star_kinds.iter().copied().chain([0x3d,0x3e]) {
            let mut out = fs::File::create(folder.join(format!("type_{kind:02x}.csv")))?;
            let count = if kind == 0x3d {8} else {6};
            write!(out, "timestamp_ms,local_time")?;
            let names: &[&str] = match kind {
                k if self.star_kinds.contains(&k) => &["centroid_x_candidate","centroid_y_candidate","flux_candidate","snr_candidate","peak_candidate","size_candidate"],
                0x3d => &["axis_a_position_candidate","axis_b_position_candidate","axis_a_base_rate_candidate","axis_b_base_rate_candidate","axis_a_correction_candidate","axis_b_correction_candidate","axis_a_target_rate_candidate","axis_b_target_rate_candidate"],
                _ => &["axis_a_position_candidate","axis_b_position_candidate","rotator_rate_candidate","rotator_correction_candidate","rotator_target_rate_candidate","rotator_position_candidate"],
            };
            for name in names { write!(out,",{name}")?; }
            writeln!(out)?;
            for r in self.records.iter().filter(|r| r.kind == kind) {
                if self.star_kinds.contains(&kind) && r.payload.len()!=24 { continue; }
                let v = if self.star_kinds.contains(&kind) { floats(r) } else { doubles(r) };
                if v.len() != count { continue; }
                write!(out, "{},{}", r.timestamp, timestamp(r.timestamp))?;
                for x in v { write!(out,",{x}")?; }
                writeln!(out)?;
            }
        }
        let mut out = fs::File::create(folder.join("estimated_centroid_errors.csv"))?;
        writeln!(out,"channel,phase,timestamp_ms,local_time,dx_px,dy_px,total_error_px,dx_arcsec,dy_arcsec,total_error_arcsec,reference_x_px,reference_y_px,scale_arcsec_per_px")?;
        for (channel,phases) in self.phases.iter().enumerate() {
            for (i,p) in phases.iter().enumerate() {
                for sample in &p.samples {
                    let e = guiding::error(sample,p,[1.0,1.0]);
                    writeln!(out,"{},{},{},{},{},{},{},{},{},{},{},{},{}",format!("0x{:04X}",self.star_kinds[channel]),i+1,sample.time,timestamp(sample.time),e[0],e[1],e[0].hypot(e[1]),e[0]*self.scale,e[1]*self.scale,e[0].hypot(e[1])*self.scale,p.reference[0],p.reference[1],self.scale)?;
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
        if r.payload.len()!=24 { return None; }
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
            if self.hide_invalid && self.star_kinds.contains(&kind) && Self::star(r).is_none() { return None; }
            if self.star_kinds.contains(&kind) && r.payload.len()!=24 { return None; }
            let values = if self.star_kinds.contains(&kind) { floats(r) } else { doubles(r) };
            let mut value = *values.get(field)?;
            if self.correction_arcsec && kind == 0x3d && (field == 4 || field == 5) { value *= 3600.0; }
            value.is_finite().then_some([self.seconds(r), value])
        }).collect::<Vec<_>>().into()
    }

    fn rms_view(&mut self, ui: &mut egui::Ui) {
        page_title(ui,"Guiding performance","Estimated star movement relative to each observation phase. Camera X/Y axes, not RA/DEC.");
        egui::Frame::group(ui.style()).inner_margin(12).show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label("Star channel:");
            for (i,&kind) in self.star_kinds.iter().enumerate() {
                let name = star_name(kind);
                if ui.selectable_value(&mut self.rms_channel,i,name).changed() { self.rms_phase = 0; }
            }
            ui.checkbox(&mut self.hide_total_error,"Hide total error");
            ui.label("Units:");
            ui.selectable_value(&mut self.rms_pixels,false,"Arcseconds");
            ui.selectable_value(&mut self.rms_pixels,true,"Pixels");
            ui.label("arcsec/px");
            ui.add(egui::DragValue::new(&mut self.scale).speed(0.001_f64).range(0.01_f64..=100.0_f64).max_decimals(4));
            if ui.button("Reset scale").clicked() { self.scale = 1.212; }
        });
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
        ui.add_space(12.0);
        let value = |n:f64| if stats.count > 0 { format!("{n:.2} {unit}") } else { "—".to_owned() };
        let normal = ui.visuals().text_color();
        metrics(ui,&[
            ("Total RMS",value(stats.total),"Estimated centroid scatter",egui::Color32::from_rgb(46,180,138)),
            ("X RMS",value(stats.x),"Camera horizontal axis",egui::Color32::LIGHT_BLUE),
            ("Y RMS",value(stats.y),"Camera vertical axis",egui::Color32::LIGHT_RED),
            ("Samples",stats.count.to_string(),"Selected statistics range",normal),
        ]);
        if stats.count > 0 {
            let mut peak=0.0_f64;
            let mut sum=0.0_f64;
            for phase in selected {
                for sample in &phase.samples {
                    if sample.time >= bounds[0] && sample.time <= bounds[1] {
                        let e=guiding::error(sample,phase,[scale;2]);
                        let radial=e[0].hypot(e[1]);
                        peak=peak.max(radial);
                        sum+=radial;
                    }
                }
            }
            ui.label(format!("Mean total error: {:.2} {unit}   ·   Peak total error: {:.2} {unit}",sum/stats.count as f64,peak));
        }
        ui.collapsing("How this estimate is calculated", |ui| {
            ui.label(format!("{} eligible phases. Invalid samples, gaps over 2.5 s and jumps over 5 px split phases; at least 30 samples are required.",phases.len()));
            ui.label("Each phase has its own median reference. The optical scale and firmware lock position are not verified. Real excursions may be excluded by phase splitting.");
        });
        let height = 265.0;
        let time = |t:u64| (t as f64-self.origin as f64)/1000.0;
        let marker = self.images.get(self.selected).filter(|r|self.in_session(r)).map(|r|time(r.timestamp));
        let group = egui::Id::new(("rms_time",self.generation,self.rms_channel,self.rms_phase));
        let colors = [egui::Color32::LIGHT_BLUE,egui::Color32::LIGHT_RED,egui::Color32::LIGHT_GREEN];
        ui.add_space(12.0);
        ui.heading(format!("Star displacement ({unit})"));
        ui.small("Signed X/Y displacement and radial total error around the estimated reference position.");
        {
            let clicked_error = Plot::new(("rms_error",self.generation,self.rms_channel,self.rms_phase,self.rms_pixels)).height(height).legend(Default::default()).link_axis(group,[true,false]).show(ui,|p| {
                for phase in selected {
                    for axis in 0..2 {
                        let points: Vec<[f64;2]> = phase.samples.iter().map(|s|[time(s.time),guiding::error(s,phase,[scale;2])[axis]]).collect();
                        let name = if axis==0 {"X displacement"} else {"Y displacement"};
                        p.line(Line::new(points).name(name).color(colors[axis]));
                    }
                    if !self.hide_total_error {
                        let points: Vec<[f64;2]> = phase.samples.iter().map(|s| {
                            let e=guiding::error(s,phase,[scale;2]);
                            [time(s.time),e[0].hypot(e[1])]
                        }).collect();
                        p.line(Line::new(points).name("Total error (estimated)").color(colors[2]));
                    }
                }
                p.vline(VLine::new(lo).name("Stats start"));
                p.vline(VLine::new(hi).name("Stats end"));
                if let Some(x)=marker { p.vline(VLine::new(x).name("Selected image").color(egui::Color32::GOLD)); }
                p.pointer_coordinate().map(|point|point.x)
            });
            ui.add_space(16.0);
            ui.heading(format!("Rolling RMS · {} seconds ({unit})",self.rms_window));
            ui.small("Trailing RMS resets at phase boundaries; partial windows included.");
            let clicked_rolling = Plot::new(("rms_rolling",self.generation,self.rms_channel,self.rms_phase,self.rms_pixels)).height(height).legend(Default::default()).link_axis(group,[true,false]).show(ui,|p| {
                for phase in selected {
                    let values = guiding::rolling(phase,[scale;2],self.rms_window*1000);
                    for axis in 0..3 {
                        let points: Vec<[f64;2]> = values.iter().map(|(t,r)|[time(*t),match axis {0=>r.x,1=>r.y,_=>r.total}]).collect();
                        p.line(Line::new(points).name(["X RMS","Y RMS","Total RMS"][axis]).color(colors[axis]));
                    }
                }
                if let Some(x)=marker { p.vline(VLine::new(x).name("Selected image").color(egui::Color32::GOLD)); }
                p.pointer_coordinate().map(|point|point.x)
            });
            let click = if clicked_error.response.clicked() {clicked_error.inner} else if clicked_rolling.response.clicked() {clicked_rolling.inner} else {None};
            if let Some(x)=click { self.select_frame_at(x); ui.ctx().request_repaint(); }
            ui.small("Time in seconds from session start. Scroll to zoom, drag to pan. Statistics range is independent of zoom. Click either plot to load the nearest image.");
        }
    }

}


fn star_name(kind:u16)->String {
    match kind {0x3a=>"Star A".into(),0x3b=>"Star B".into(),0x3c=>"Star C".into(),_=>format!("Candidate 0x{kind:04X}")}
}
fn star_color(i:usize)->egui::Color32 {
    let palette=[egui::Color32::LIGHT_BLUE,egui::Color32::LIGHT_RED,egui::Color32::LIGHT_GREEN,egui::Color32::from_rgb(190,130,240),egui::Color32::from_rgb(240,160,90)];
    if i<palette.len() {palette[i]} else {egui::Color32::from_rgb((80+i.wrapping_mul(71)%150) as u8,(80+i.wrapping_mul(113)%150) as u8,(80+i.wrapping_mul(43)%150) as u8)}
}
fn page_title(ui: &mut egui::Ui, title: &str, description: &str) {
    ui.label(egui::RichText::new(title).size(29.0).strong());
    ui.label(description);
    ui.add_space(18.0);
}

fn metrics(ui: &mut egui::Ui, values: &[(&str,String,&str,egui::Color32)]) {
    let count = if ui.available_width() < 740.0 {2} else {4};
    for row in values.chunks(count) {
        ui.columns(row.len(),|cols| {
            for (col,(label,value,detail,color)) in cols.iter_mut().zip(row) {
                egui::Frame::group(col.style()).inner_margin(14).show(col,|ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(egui::RichText::new(*label).size(13.0).strong());
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(value.as_str()).size(25.0).strong().color(*color));
                    ui.add_space(4.0);
                    ui.small(*detail);
                });
            }
        });
        ui.add_space(8.0);
    }
}

impl Viewer {
    fn open_dialog(&mut self) {
        if let Some(p) = rfd::FileDialog::new().pick_folder() {
            if let Err(e) = self.load(p) { self.status = format!("Could not open session: {e}"); }
        }
    }

    fn overview(&mut self, ui: &mut egui::Ui) {
        page_title(ui,"Session overview","Explore guiding performance, recorded stars and camera images.");
        let phases = self.phases.first().map(Vec::as_slice).unwrap_or(&[]);
        let first_name = self.star_kinds.first().map(|&k|star_name(k)).unwrap_or_else(||"No star channels".into());
        let phase_detail=format!("{first_name} · eligible phases");
        let r = guiding::rms(phases,[self.scale;2],[self.origin,self.end]);
        let sec = self.end.saturating_sub(self.origin)/1000;
        let normal = ui.visuals().text_color();
        let valid = self.records.iter().filter(|r| self.star_kinds.contains(&r.kind) && self.in_session(r) && Self::star(r).is_some()).count();
        metrics(ui,&[
            ("Estimated total RMS",if r.count > 0 {format!("{:.2} ″",r.total)} else {"—".into()},phase_detail.as_str(),egui::Color32::from_rgb(46,180,138)),
            ("Duration",format!("{}h {:02}m",sec/3600,(sec/60)%60),"Displayed session",normal),
            ("Guide frames",self.images.len().to_string(),"Recorded JPEG images",normal),
            ("Valid star samples",valid.to_string(),"All enabled star channels",normal),
            ("Session start",timestamp(self.origin).chars().take(16).collect(),"Local time",normal),
            ("Pixel scale",format!("{:.3} ″/px",self.scale),"Adjustable estimate",normal),
            ("Observation phases",phases.len().to_string(),phase_detail.as_str(),normal),
            ("Telemetry records",self.records.len().to_string(),"All loaded records",normal),
        ]);
        ui.add_space(12.0);
        let mut next = self.tab;
        ui.horizontal_wrapped(|ui| {
            if ui.button("Explore guiding performance").clicked() { next=4; }
            if ui.button("Browse guide images").clicked() { next=0; }
            if ui.button("Inspect guide stars").clicked() { next=1; }
        });
        ui.add_space(18.0);
        ui.heading("Guiding trend");
        ui.small(format!("Estimated 60-second rolling total RMS for {first_name}."));
        Plot::new(("overview",self.generation)).height(280.0).legend(Default::default()).show(ui,|p| {
            for phase in phases {
                let points: Vec<[f64;2]> = guiding::rolling(phase,[self.scale;2],60_000).iter().map(|(t,r)|[(*t as f64-self.origin as f64)/1000.0,r.total]).collect();
                p.line(Line::new(points).name("Total RMS (arcsec)").color(egui::Color32::from_rgb(46,180,138)));
            }
        });
        ui.add_space(10.0);
        ui.small("Experimental analysis: RMS is estimated from camera centroids, not the firmware's internal lock position. See Advanced for details.");
        self.tab=next;
    }

    fn images_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
            ui.heading("Guide camera");
            ui.small("Click a graph or use the frame slider");
            ui.add_space(8.0);
            if self.images.is_empty() { ui.label("No image records loaded."); return; }
            let old = self.selected;
            ui.horizontal(|ui| {
                if ui.button("Previous").clicked() { self.selected = self.selected.saturating_sub(1); }
                if ui.button("Next").clicked() { self.selected = (self.selected+1).min(self.images.len()-1); }
            });
            ui.spacing_mut().slider_width = (ui.available_width()-20.0).max(80.0);
            ui.add(egui::Slider::new(&mut self.selected, 0..=self.images.len()-1).show_value(false));
            ui.strong(format!("Frame {} of {}", self.selected+1,self.images.len()));
            ui.collapsing("Overlay settings", |ui| {
                ui.checkbox(&mut self.hide_overlay,"Hide star markers");
                ui.checkbox(&mut self.hide_labels,"Hide labels");
                ui.checkbox(&mut self.active_overlay_only,"Selected star only");
                for (i,&kind) in self.star_kinds.iter().enumerate() {
                let name = star_name(kind);
                    if ui.selectable_value(&mut self.rms_channel,i,name).changed() { self.rms_phase=0; }
                }
            });
            let r = &self.images[self.selected];
            ui.label(timestamp(r.timestamp));
            if let Some(t)=self.clicked_time { ui.small(format!("Nearest recorded frame · {:.2} s from clicked time",r.timestamp.abs_diff(t) as f64/1000.0)); }
            if old != self.selected { self.texture = None; self.clicked_time=None; }
            if self.texture.is_none() {
                if let Some(decoded) = jpeg(r).and_then(|b| image::load_from_memory_with_format(b,image::ImageFormat::Jpeg).ok()) {
                    let rgba = decoded.to_rgba8();
                    let size = [rgba.width() as usize, rgba.height() as usize];
                    self.texture = Some(ctx.load_texture("guide_frame", egui::ColorImage::from_rgba_unmultiplied(size,rgba.as_raw()), Default::default()));
                }
            }
            if let Some(tex) = &self.texture {
                let scale = (ui.available_width()/tex.size_vec2().x).min(620.0/tex.size_vec2().y).min(1.0);
                ui.add_space(12.0);
                let response = ui.image((tex.id(),tex.size_vec2()*scale));
                let size = tex.size_vec2();
                for (i,&kind) in self.star_kinds.iter().enumerate() {
                    let color=star_color(i);
                    if let Some((sample,v)) = self.nearest_star(kind,r.timestamp) {
                        if !self.hide_overlay && (!self.active_overlay_only || i == self.rms_channel) && v[0] < size.x as f64 && v[1] < size.y as f64 {
                            let pos = response.rect.min + egui::vec2(v[0] as f32 / size.x * response.rect.width(), v[1] as f32 / size.y * response.rect.height());
                            ui.painter().circle_stroke(pos,6.0,egui::Stroke::new(1.5_f32,color));
                            if !self.hide_labels { ui.painter().text(pos+egui::vec2(8.0,-8.0),egui::Align2::LEFT_BOTTOM,star_name(kind),egui::FontId::proportional(14.0),color); }
                        }
                        egui::Frame::group(ui.style()).inner_margin(12).show(ui,|ui| {
                            ui.colored_label(color,egui::RichText::new(star_name(kind)).strong());
                            ui.label(format!("Position: {:.2}, {:.2} px   •   Time offset: {} ms",v[0],v[1],sample.timestamp.abs_diff(r.timestamp)));
                            ui.label(format!("Flux {:.1}   •   SNR {:.1}   •   Peak {:.0}   •   Size {:.2}",v[2],v[3],v[4],v[5]));
                        });
                    }
                }
                ui.small("Yellow line in the graphs marks the selected frame. Star metrics are experimental; matches within 1 second.");
                if !self.in_session(r) { ui.small("Frame outside displayed telemetry time cluster."); }
            } else { ui.label("JPEG decoding failed."); }
    }

    fn advanced(&mut self, ui: &mut egui::Ui) {
        page_title(ui,"Advanced","Raw telemetry, experimental assumptions and diagnostic settings.");
        ui.checkbox(&mut self.hide_invalid,"Hide invalid star samples in raw plots");
        ui.checkbox(&mut self.correction_arcsec,"Convert candidate correction rates to arcsec/s");
        ui.label(format!("Displayed session: {} — {}",timestamp(self.origin),timestamp(self.end)));
        ui.label(format!("Records outside session: {}",self.records.iter().filter(|r| !self.in_session(r)).count()));
        ui.label(format!("Invalid star samples: {}",self.records.iter().filter(|r| self.star_kinds.contains(&r.kind) && self.in_session(r) && Self::star(r).is_none()).count()));
        ui.add_space(12.0);
        ui.heading("Record types");
        for (id,desc) in [("0x3A / 0x3B / 0x3C","Star channels A / B / C: centroid, candidate flux, SNR, peak and size"),("0x3D","Candidate mount position, model rate, correction and target rate"),("0x3E","Candidate rotator position and rates"),("0x44","JPEG camera frames"),("0x38","Unresolved telemetry")] {
            ui.horizontal_wrapped(|ui| {ui.monospace(id);ui.label(desc);});
        }
        ui.add_space(12.0);
        ui.heading("Record inventory");
        egui::Grid::new("record_inventory").striped(true).show(ui,|ui| {
            ui.strong("Type"); ui.strong("Payload bytes"); ui.strong("Count"); ui.end_row();
            for &(k,l,n) in &self.inventory { ui.monospace(format!("0x{k:04X}")); ui.label(l.to_string()); ui.label(n.to_string()); ui.end_row(); }
        });
        ui.add_space(12.0);
        ui.heading("Additional star channels (experimental)");
        ui.label("Unknown 24-byte record types with plausible centroid fields are candidates only. Enable manually after inspecting the format; this does not establish that the firmware uses the stars for guiding.");
        let candidates=self.candidate_kinds.clone();
        if candidates.is_empty() { ui.label("No additional candidate types detected in this session."); }
        let mut changed=false;
        for k in candidates {
            let mut enabled=self.star_kinds.contains(&k);
            if ui.checkbox(&mut enabled,format!("Enable candidate 0x{k:04X}")).changed() {
                if enabled {self.star_kinds.push(k);} else {self.star_kinds.retain(|&x|x!=k);}
                changed=true;
            }
        }
        if changed { self.rebuild_phases(); self.generation+=1; }
        ui.heading("Analysis limitations");
        ui.label("Star roles, axis identities, correction units and the default image scale are not manufacturer-confirmed. X/Y are camera axes, not RA/DEC. Phase segmentation may omit real excursions; it is not confirmed dither detection.");
    }

    fn telemetry_view(&mut self, ui: &mut egui::Ui) {
        match self.tab {
            1 => page_title(ui,"Guide stars","Inspect candidate brightness, signal quality and size of recorded stars."),
            2 => page_title(ui,"Mount motion","Explore estimated position and tracking rates of the mount."),
            3 => page_title(ui,"Field rotator","Explore candidate rotator position and rates."),
            _ => page_title(ui,"Guiding","Inspect recorded correction rates and star positions."),
        }
        if self.tab == 0 { ui.checkbox(&mut self.correction_arcsec,"Show correction rates in arcsec/s (estimated conversion)"); }
            type Series = (u16,usize,String);
            let stars = |field| self.star_kinds.iter().map(|&k|(k,field,star_name(k))).collect::<Vec<Series>>();
            let plots: Vec<(&str,Vec<Series>)> = match self.tab {
                1 => vec![("Candidate flux",stars(2)),("Candidate SNR",stars(3)),("Peak intensity (raw)",stars(4)),("Candidate star size (px)",stars(5))],
                2 => vec![("Candidate mount position (raw)",vec![(0x3d,0,"Azimuth?".into()),(0x3d,1,"Altitude?".into())]),("Candidate model rates (raw)",vec![(0x3d,2,"Axis A model".into()),(0x3d,3,"Axis B model".into())]),("Candidate target rates (raw)",vec![(0x3d,6,"Axis A target".into()),(0x3d,7,"Axis B target".into())])],
                3 => vec![("Candidate rotator position (raw)",vec![(0x3e,5,"Rotator position?".into())]),("Candidate rotator rates (raw)",vec![(0x3e,2,"Model".into()),(0x3e,3,"Correction".into()),(0x3e,4,"Target".into())])],
                _ => vec![(if self.correction_arcsec {"Candidate guiding corrections (arcsec/s, provisional)"} else {"Candidate guiding corrections (raw)"},vec![(0x3d,4,"Azimuth? (field 5)".into()),(0x3d,5,"Altitude? (field 6)".into())]),("Star centroid X (candidate px)",stars(0)),("Star centroid Y (candidate px)",stars(1))],
            };
            let height = 240.0;
            {
                for (title,series) in plots {
                    ui.add_space(12.0);
                    ui.heading(title);
                    let result = Plot::new((self.generation,title)).height(height).legend(Default::default()).link_axis(egui::Id::new(("time",self.generation)),[true,false]).show(ui, |p| {
                        for (i,(kind,field,name)) in series.into_iter().enumerate() {
                            p.line(Line::new(self.series(kind,field)).name(name).color(star_color(i)));
                        }
                        if let Some(r) = self.images.get(self.selected).filter(|r| self.in_session(r)) {
                            p.vline(VLine::new(self.seconds(r)).name("Selected image").color(egui::Color32::GOLD));
                        }
                        p.pointer_coordinate().map(|point|point.x)
                    });
                    if self.tab==0 && result.response.clicked() {
                        if let Some(x)=result.inner { self.select_frame_at(x); ui.ctx().request_repaint(); }
                    }
                }
            }
            ui.label("Horizontal axis: seconds since displayed time cluster start. Scroll to zoom; drag to pan. Click a graph to load the nearest recorded image.");
    }
}

impl eframe::App for Viewer {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.add_space(7.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(egui::RichText::new("DRACO").size(21.0).strong());
                ui.label("Guide Log Viewer");
                ui.separator();
                if ui.add(egui::Button::new("Open session").fill(egui::Color32::from_rgb(39,101,159))).clicked() { self.open_dialog(); }
                if ui.add_enabled(self.folder.is_some(),egui::Button::new("Export CSV + images")).clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        self.status = match self.export(&p) { Ok(()) => format!("Exported to {}",p.display()), Err(e)=>format!("Export failed: {e}") };
                    }
                }
                if let Some(folder)=&self.folder { ui.label(folder.file_name().unwrap_or_default().to_string_lossy().as_ref()); }
                if ui.button(if self.light_theme {"Dark theme"} else {"Light theme"}).clicked() {
                    self.light_theme = !self.light_theme;
                    ctx.set_visuals(if self.light_theme {egui::Visuals::light()} else {egui::Visuals::dark()});
                }
            });
            ui.add_space(7.0);
        });
        egui::TopBottomPanel::bottom("status").show(ctx,|ui| {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.small(if self.status.is_empty() {"Ready · Open a session folder"} else {&self.status});
                ui.separator();
                ui.small("Experimental telemetry decoding");
            });
            ui.add_space(4.0);
        });
        egui::SidePanel::left("navigation").resizable(false).exact_width(190.0).show(ctx,|ui| {
            ui.add_space(16.0);
            ui.label(egui::RichText::new("SESSION").size(12.0).strong());
            ui.add_space(8.0);
            for (id,name) in [(5,"Overview"),(0,"Guiding"),(4,"Guiding performance"),(1,"Guide stars")] {
                if ui.add_sized([ui.available_width(),36.0],egui::Button::new(name).selected(self.tab==id)).clicked() { self.tab=id; }
            }
            ui.add_space(20.0);
            ui.label(egui::RichText::new("DIAGNOSTICS").size(12.0).strong());
            ui.add_space(8.0);
            for (id,name) in [(2,"Mount motion"),(3,"Field rotator"),(7,"Advanced")] {
                if ui.add_sized([ui.available_width(),36.0],egui::Button::new(name).selected(self.tab==id)).clicked() { self.tab=id; }
            }
            ui.add_space(16.0);
            ui.separator();
            ui.small("Local analysis only");
            ui.small("Source files are never modified.");
        });
        if self.folder.is_some() && (self.tab == 0 || self.tab == 4) {
            let width = (ctx.screen_rect().width()*0.32).clamp(240.0,520.0);
            egui::SidePanel::right("guiding_camera").resizable(true)
                .default_width(width).min_width(220.0)
                .max_width((ctx.screen_rect().width()-460.0).max(220.0))
                .show(ctx,|ui| {
                    egui::ScrollArea::vertical().id_salt("guiding_camera_scroll").show(ui,|ui| {
                        ui.add_space(12.0);
                        self.images_view(ui,ctx);
                    });
                });
        }
        egui::CentralPanel::default().show(ctx,|ui| {
            egui::ScrollArea::vertical().id_salt(("page",self.tab)).show(ui,|ui| {
                ui.add_space(12.0);
                if self.folder.is_none() {
                    page_title(ui,"Welcome to Draco Guide Log Viewer","Turn your telescope's recorded guiding logs into readable graphs and images.");
                    egui::Frame::group(ui.style()).inner_margin(24).show(ui,|ui| {
                        ui.heading("Open an observation session");
                        ui.label("Select a storageNNNN folder from the Draco's .log directory, containing storage and optionally img.");
                        ui.add_space(12.0);
                        if ui.button("Choose session folder").clicked() { self.open_dialog(); }
                    });
                    return;
                }
                match self.tab {
                    5 => self.overview(ui),
                    7 => self.advanced(ui),
                    4 => self.rms_view(ui),
                    _ => self.telemetry_view(ui),
                }
            });
        });
    }
}

fn main() -> eframe::Result<()> {
    let rgba = image::load_from_memory_with_format(include_bytes!("../assets/icon.png"), image::ImageFormat::Png).expect("embedded application icon").to_rgba8();
    let icon = egui::IconData { width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw() };
    eframe::run_native("Draco Guide Log Viewer", eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1400.0,900.0]).with_min_inner_size([800.0,600.0]).with_icon(icon),
        ..Default::default()
    }, Box::new(|cc| {
        let mut style = (*cc.egui_ctx.style()).clone();
        style.spacing.item_spacing = egui::vec2(10.0,8.0);
        style.spacing.button_padding = egui::vec2(12.0,7.0);
        for (kind,size) in [(egui::TextStyle::Body,15.0),(egui::TextStyle::Button,14.0),(egui::TextStyle::Small,12.0),(egui::TextStyle::Heading,21.0)] {
            style.text_styles.insert(kind,egui::FontId::proportional(size));
        }
        cc.egui_ctx.set_style(style);
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        Ok(Box::new(Viewer {tab:5,..Default::default()}))
    }))
}

#[cfg(test)]
mod viewer_tests {
    use super::*;
    #[test]
    fn graph_click_picks_nearest_in_session_frame() {
        let mut v=Viewer {origin:100_000,end:200_000,..Default::default()};
        v.images = [99_900,110_000,130_000,200_100].into_iter().map(|timestamp| Record {kind:0x44,timestamp,payload:vec![]}).collect();
        v.select_frame_at(26.0);
        assert_eq!(v.selected,2);
        assert_eq!(v.clicked_time,Some(126_000));
        v.select_frame_at(0.0);
        assert_eq!(v.selected,1);
        v.select_frame_at(100.0);
        assert_eq!(v.selected,2);
    }
}
