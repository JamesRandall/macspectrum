//! Several computers on one network wire: ZX Net between Interface 1s, and QLNET, which is the same.
//! They're run an instruction at a time, whichever's furthest behind, so each bit's heard as it's sent.

use crate::computer::Stop;
use crate::session::Session;

/// Runs each for some seconds, together. Says why each stopped; one that's been stopped stays put.
pub fn run(machines: &mut [&mut Session], seconds: f64) -> Vec<Stop> {
    let n = machines.len();
    // Each keeps its own time: what matters is how far each has gone since here.
    let from: Vec<u64> = machines.iter().map(|s| s.c.now()).collect();
    let hz: Vec<f64> = machines.iter().map(|s| s.c.hz() as f64).collect();
    let mut stops = vec![Stop::Done; n];
    let mut going: Vec<bool> = vec![true; n];
    let mut times = vec![0f64; n];
    let mut out: Vec<bool> = machines.iter().map(|s| s.c.net_out()).collect();
    let mut wire = out.iter().any(|o| *o);
    for s in machines.iter_mut() {
        s.begin_slice();
        s.c.set_net_in(wire);
    }
    while let Some(i) = (0..n).filter(|i| going[*i] && times[*i] < seconds).min_by(|a, b| times[*a].total_cmp(&times[*b])) {
        let s = &mut *machines[i];
        if s.step_in_slice() == Stop::Debugger {
            stops[i] = Stop::Debugger;
            going[i] = false;
        }
        if s.c.picture().ready {
            s.c.picture_mut().ready = false;
            if stops[i] == Stop::Done {
                stops[i] = Stop::Frame;
            }
        }
        times[i] = (s.c.now() - from[i]) as f64 / hz[i];
        let o = s.c.net_out();
        if o != out[i] {
            out[i] = o;
            let w = out.iter().any(|o| *o);
            if w != wire {
                wire = w;
                for s in machines.iter_mut() {
                    s.c.set_net_in(wire);
                }
            }
        }
    }
    stops
}
