//! Estimated centroid scatter, not the firmware's lock-position error.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub time: u64,
    pub x: f64,
    pub y: f64,
}
#[derive(Debug)]
pub struct Phase {
    pub samples: Vec<Sample>,
    pub reference: [f64; 2],
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Rms {
    pub x: f64,
    pub y: f64,
    pub total: f64,
    pub count: usize,
}
fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 0 { (v[n/2-1]+v[n/2])/2.0 } else { v[n/2] }
}
pub fn phases(mut samples: Vec<Sample>, gap_ms: u64, jump_px: f64, minimum: usize) -> Vec<Phase> {
    samples.sort_by_key(|s| s.time);
    let mut result = Vec::new();
    let mut group = Vec::<Sample>::new();
    let finish = |group: &mut Vec<Sample>, result: &mut Vec<Phase>| {
        if !group.is_empty() && group.len() >= minimum {
            let reference = [median(group.iter().map(|s| s.x).collect()), median(group.iter().map(|s| s.y).collect())];
            result.push(Phase { samples: std::mem::take(group), reference });
        } else { group.clear(); }
    };
    for s in samples {
        if !s.x.is_finite() || !s.y.is_finite() || s.x < 0.0 || s.y < 0.0 {
            finish(&mut group, &mut result);
            continue;
        }
        if let Some(p) = group.last() {
            if s.time.saturating_sub(p.time) > gap_ms || (s.x-p.x).hypot(s.y-p.y) > jump_px {
                finish(&mut group, &mut result);
            }
        }
        group.push(s);
    }
    finish(&mut group, &mut result);
    result
}
pub fn error(s: &Sample, p: &Phase, scale: [f64; 2]) -> [f64; 2] {
    [(s.x-p.reference[0])*scale[0], (s.y-p.reference[1])*scale[1]]
}
fn from_squares(x: f64, y: f64, count: usize) -> Rms {
    if count == 0 { return Rms::default(); }
    let n = count as f64;
    Rms { x: (x.max(0.0)/n).sqrt(), y: (y.max(0.0)/n).sqrt(), total: ((x+y).max(0.0)/n).sqrt(), count }
}
pub fn rms<'a>(phases: impl IntoIterator<Item=&'a Phase>, scale: [f64; 2], bounds: [u64; 2]) -> Rms {
    let (mut x, mut y, mut n) = (0.0,0.0,0);
    for p in phases {
        for s in &p.samples {
            if s.time < bounds[0] || s.time > bounds[1] { continue; }
            let e = error(s,p,scale);
            x += e[0]*e[0]; y += e[1]*e[1]; n += 1;
        }
    }
    from_squares(x,y,n)
}
/// Trailing RMS, reset at each phase; partial windows are included.
pub fn rolling(p: &Phase, scale: [f64; 2], window_ms: u64) -> Vec<(u64,Rms)> {
    let mut out = Vec::with_capacity(p.samples.len());
    let (mut x,mut y,mut left) = (0.0,0.0,0);
    for (right,s) in p.samples.iter().enumerate() {
        let e = error(s,p,scale); x += e[0]*e[0]; y += e[1]*e[1];
        while left < right && s.time.saturating_sub(p.samples[left].time) > window_ms {
            let e = error(&p.samples[left],p,scale); x -= e[0]*e[0]; y -= e[1]*e[1]; left += 1;
        }
        out.push((s.time,from_squares(x,y,right-left+1)));
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn known_rms_and_scale() {
        let p = phases(vec![Sample{time:0,x:9.,y:10.},Sample{time:1000,x:11.,y:10.}],2500,5.,2);
        assert_eq!(p[0].reference,[10.,10.]);
        let r = rms(&p,[2.,3.],[0,u64::MAX]);
        assert_eq!(r.x,2.); assert_eq!(r.y,0.); assert_eq!(r.total,2.); assert_eq!(r.count,2);
        assert_eq!(rolling(&p[0],[2.,3.],500)[1].1.count,1);
    }
    #[test]
    fn splits_gaps_jumps_and_invalid() {
        let p = phases(vec![Sample{time:0,x:1.,y:1.},Sample{time:1000,x:9.,y:1.},Sample{time:2000,x:-1.,y:-1.},Sample{time:3000,x:9.,y:1.},Sample{time:9000,x:9.,y:1.}],2500,5.,1);
        assert_eq!(p.len(),4);
        assert_eq!(rms(&p,[1.,1.],[1000,3000]).count,2);
    }
}
