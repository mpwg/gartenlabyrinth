// SPDX-License-Identifier: AGPL-3.0-or-later
//! Pace the world independently of the HUD. A slow camera turn first costs
//! distant detail, then render resolution. Require sustained headroom on return.
use super::*;
use std::sync::mpsc::{self, Receiver, Sender};

#[derive(Default)]
pub(super) struct Budget {
    frames: u32,
    elapsed: f32,
    late: u32,
    healthy: f32,
    level: usize,
    gpu_ms: Option<f32>,
}

impl Budget {
    pub fn pressure(&self) -> f32 {
        (self.level as f32 * 0.25).min(1.)
    }
    pub fn scale(&self) -> f32 {
        [1., 1., 0.92, 0.84, 0.76, 0.68, 0.60][self.level]
    }

    pub fn update(&mut self, ms: f32, target: f32, gpu: Option<f32>) {
        // Exclude warm-up, resuming after suspension and offline captures.
        if !(0.1..100.).contains(&ms) || target <= 0. {
            return;
        }
        if let Some(duration) = gpu.filter(|t| (0.1..100.).contains(t)) {
            self.gpu_ms = Some(
                self.gpu_ms
                    .map_or(duration, |old| old * 0.55 + duration * 0.45),
            );
        }
        let limit = target.max(1000. / 60.);
        self.elapsed += ms;
        self.frames += 1;
        self.late += u32::from(ms > limit * 1.12);
        // Judge a short window, not a single late frame. A ProMotion display
        // can present at 80/90 Hz even when the preferred interval is 120 Hz.
        if self.frames < 12 && self.late < 4 {
            return;
        }
        let avg = self.elapsed / self.frames as f32;
        let goal = target.max(10.);
        let busy = self.gpu_ms.is_some_and(|t| t > goal * 1.08);
        // A system-imposed 60 Hz cap on a 120 Hz screen is not GPU load.
        let capped = avg <= limit * 1.04 && self.gpu_ms.is_some_and(|t| t < goal * 0.84);
        let slow = (avg > goal * 1.19 && !capped) || self.late >= 3;
        if slow || busy {
            let jump = if avg > limit * 1.12 || self.late >= 4 {
                2
            } else {
                1
            };
            self.level = (self.level + jump).min(6);
            self.healthy = 0.;
            self.gpu_ms = None;
        } else if self.late <= 1
            && (avg <= goal * 1.04 || capped)
            && self.gpu_ms.is_none_or(|t| t < goal * 0.84)
        {
            self.healthy += self.elapsed;
            if self.healthy >= 1450. {
                self.level = self.level.saturating_sub(1);
                self.healthy = 0.;
            }
        } else {
            self.healthy = 0.;
        }
        self.elapsed = 0.;
        self.frames = 0;
        self.late = 0;
    }
}

/// A single reusable pair. Never wait for a result or overwrite a pending
/// mapping. The frame-interval controller also works without GPU timestamps.
pub(super) struct Timer {
    query: QuerySet,
    resolved: Buffer,
    staging: Buffer,
    pending: bool,
    skip: u8,
    tx: Sender<Option<f32>>,
    rx: Receiver<Option<f32>>,
    period: f32,
}
impl Timer {
    pub fn new(ctx: &Context) -> Option<Self> {
        let d = &ctx.device;
        if !d.features().contains(Features::TIMESTAMP_QUERY) {
            return None;
        }
        let query = d.create_query_set(&QuerySetDescriptor {
            label: Some("Gartenzeit"),
            ty: QueryType::Timestamp,
            count: 2,
        });
        let buffer = |usage| {
            d.create_buffer(&BufferDescriptor {
                label: Some("Bildzeit"),
                size: 16,
                usage,
                mapped_at_creation: false,
            })
        };
        let (tx, rx) = mpsc::channel();
        Some(Self {
            query,
            resolved: buffer(BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC),
            staging: buffer(BufferUsages::COPY_DST | BufferUsages::MAP_READ),
            pending: false,
            skip: 0,
            tx,
            rx,
            period: ctx.queue.get_timestamp_period() * 1e-6,
        })
    }
    pub fn sample(&mut self) -> Option<f32> {
        if self.pending
            && let Ok(time) = self.rx.try_recv()
        {
            self.pending = false;
            return time;
        }
        None
    }
    pub fn writes(&self, start: bool) -> Option<RenderPassTimestampWrites<'_>> {
        (!self.pending && self.skip == 0).then_some(RenderPassTimestampWrites {
            query_set: &self.query,
            beginning_of_pass_write_index: start.then_some(0),
            end_of_pass_write_index: (!start).then_some(1),
        })
    }
    pub fn finish(&mut self, encoder: &mut CommandEncoder) {
        if self.pending {
            return;
        }
        if self.skip > 0 {
            self.skip -= 1;
            return;
        }
        encoder.resolve_query_set(&self.query, 0..2, &self.resolved, 0);
        encoder.copy_buffer_to_buffer(&self.resolved, 0, &self.staging, 0, 16);
        let tx = self.tx.clone();
        let data = self.staging.clone();
        let period = self.period;
        encoder.map_buffer_on_submit(&self.staging, MapMode::Read, .., move |res| {
            let ms = res.ok().and_then(|_| {
                let time = data.get_mapped_range(..).ok().map(|bytes| {
                    let [start, end] = bytemuck::pod_read_unaligned::<[u64; 2]>(&bytes);
                    end.saturating_sub(start) as f32 * period
                });
                data.unmap();
                time
            });
            let _ = tx.send(ms);
        });
        self.pending = true;
        self.skip = 6;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_native_detail_at_display_cadence_and_ignores_single_stalls() {
        for hz in [30., 45., 60., 120.] {
            let mut budget = Budget::default();
            let dt = 1000. / hz;
            for i in 0..250 {
                budget.update(if i == 24 { 43. } else { dt }, dt, None);
            }
            assert_eq!(budget.pressure(), 0.);
        }
    }

    #[test]
    fn display_capped_at_sixty_with_idle_gpu_keeps_full_resolution() {
        let mut b = Budget::default();
        for _ in 0..180 {
            b.update(1000. / 60., 1000. / 120., Some(6.));
        }
        assert_eq!(b.pressure(), 0.);
    }

    #[test]
    fn load_sheds_distant_detail_first_and_recovery_takes_longer() {
        let mut b = Budget::default();
        for _ in 0..12 {
            b.update(8.33, 8.33, Some(12.));
        }
        assert!(b.pressure() > 0.);
        assert_eq!(b.scale(), 1.);
        for _ in 0..16 {
            b.update(22., 8.33, None);
        }
        assert!(b.scale() < 0.8);
        let floor = b.scale();
        for _ in 0..100 {
            b.update(8.33, 8.33, Some(6.));
        }
        assert_eq!(b.scale(), floor);
        for _ in 0..1200 {
            b.update(8.33, 8.33, Some(6.));
        }
        assert_eq!(b.pressure(), 0.);
    }
}
