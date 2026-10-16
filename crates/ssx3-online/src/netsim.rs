//! A bad network on purpose, for testing a race on one machine: each packet
//! sent is held for a latency with jitter (so packets also overtake each
//! other) or lost. `SSX3_ONLINE_NETSIM=<latency ms>,<jitter ms>,<loss %>`
//! puts it under a race's packets (the sender's side, so with it on both
//! machines each direction gets it).

/// The network's faults.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NetSim {
    /// One way (ms).
    pub latency: f64,
    /// ± this much more or less (ms), evenly.
    pub jitter: f64,
    /// The share of packets lost (0–1).
    pub loss: f64,
    state: u64,
}

impl NetSim {
    pub fn new(latency: f64, jitter: f64, loss: f64, seed: u64) -> NetSim {
        NetSim { latency: latency.max(0.0), jitter: jitter.max(0.0), loss: loss.clamp(0.0, 1.0), state: seed | 1 }
    }

    /// `latency,jitter,loss%` (`30,10,5`); missing parts 0.
    pub fn parse(s: &str, seed: u64) -> Option<NetSim> {
        let parts: Vec<f64> = s.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
        let get = |i: usize| parts.get(i).copied().unwrap_or(0.0);
        (!parts.is_empty() && parts.len() <= 3).then(|| NetSim::new(get(0), get(1), get(2) / 100.0, seed))
    }

    /// xorshift64*, from 0 to 1.
    fn next(&mut self) -> f64 {
        self.state ^= self.state >> 12;
        self.state ^= self.state << 25;
        self.state ^= self.state >> 27;
        (self.state.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }

    /// When a packet sent `now` (ms) arrives, or none: lost.
    pub fn plan(&mut self, now: f64) -> Option<f64> {
        if self.next() < self.loss {
            return None;
        }
        let jitter = (self.next() * 2.0 - 1.0) * self.jitter;
        Some(now + (self.latency + jitter).max(0.0))
    }
}

/// Packets held until they are due.
#[derive(Debug, Clone)]
pub struct Held<T> {
    queue: Vec<(f64, T)>,
}

impl<T> Default for Held<T> {
    fn default() -> Self {
        Held { queue: Vec::new() }
    }
}

impl<T> Held<T> {
    pub fn push(&mut self, due: f64, packet: T) {
        self.queue.push((due, packet));
    }

    /// Those due by `now`, in the order they come due.
    pub fn due(&mut self, now: f64) -> Vec<T> {
        let mut due: Vec<(f64, T)> = Vec::new();
        let mut i = 0;
        while i < self.queue.len() {
            if self.queue[i].0 <= now {
                due.push(self.queue.swap_remove(i));
            } else {
                i += 1;
            }
        }
        due.sort_by(|a, b| a.0.total_cmp(&b.0));
        due.into_iter().map(|(_, p)| p).collect()
    }

    pub fn len(&self) -> usize {
        self.queue.len()
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delays_jitters_and_loses_about_as_asked() {
        let mut n = NetSim::parse("30,10,5", 7).unwrap();
        let plans: Vec<Option<f64>> = (0..10_000).map(|_| n.plan(1000.0)).collect();
        let lost = plans.iter().filter(|p| p.is_none()).count();
        assert!((400..600).contains(&lost), "{lost} lost");
        assert!(plans.iter().flatten().all(|&t| (1020.0..=1040.0).contains(&t)));
        let mean = plans.iter().flatten().sum::<f64>() / plans.iter().flatten().count() as f64;
        assert!((mean - 1030.0).abs() < 0.5, "{mean}");
        assert_eq!(NetSim::parse("x", 1), None);
        assert_eq!(NetSim::parse("20", 1).map(|n| (n.latency, n.jitter, n.loss)), Some((20.0, 0.0, 0.0)));
    }

    #[test]
    fn held_packets_come_out_when_due_in_order() {
        let mut h = Held::default();
        h.push(30.0, 'a');
        h.push(10.0, 'b');
        h.push(20.0, 'c');
        assert_eq!(h.due(5.0), Vec::<char>::new());
        assert_eq!(h.due(25.0), vec!['b', 'c']);
        assert_eq!(h.due(100.0), vec!['a']);
        assert!(h.is_empty());
    }
}
