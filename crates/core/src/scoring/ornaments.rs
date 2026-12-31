use super::*;

impl IncrementalScorer {
    pub(super) fn ornament_association(&self, calibrated: f64, instrument: Instrument) -> bool {
        let association_ms = (2.0 * self.config.boundaries().2).max(80.0);
        self.ornaments.iter().any(|ornament| {
            ornament.instrument == instrument
                && (calibrated - ornament.target_ms).abs() <= association_ms
                && ornament.principal_target_ms - calibrated >= 15.0 - 0.000_001
        })
    }

    pub(super) fn ornament_associated_invalid(&self, index: usize) -> bool {
        let Some(calibrated) = self
            .invalid_calibrated_ms
            .get(index)
            .copied()
            .filter(|value| value.is_finite())
        else {
            return false;
        };
        let Some(result) = self.invalid_results.get(index) else {
            return false;
        };
        result.judgement == Judgement::Extra
            && self.ornament_association(calibrated, result.instrument.matching_identity())
    }

    pub(super) fn ornament_filtered_invalid(&self) -> (Vec<HitResult>, usize) {
        if self.ornaments.is_empty() {
            return (self.invalid_results.clone(), 0);
        }
        let match_ms = self.config.boundaries().2;
        let association_ms = (2.0 * match_ms).max(80.0);
        let mut used = vec![false; self.ornaments.len()];
        let mut detected = 0usize;
        let mut kept = Vec::with_capacity(self.invalid_results.len());
        for (index, result) in self.invalid_results.iter().enumerate() {
            if result.judgement != Judgement::Extra {
                kept.push(result.clone());
                continue;
            }
            let calibrated = self.invalid_calibrated_ms.get(index).copied();
            if !calibrated.is_some_and(f64::is_finite) {
                kept.push(result.clone());
                continue;
            }
            let calibrated = calibrated.unwrap_or_default();
            let instrument = result.instrument.matching_identity();
            let mut best: Option<(f64, usize)> = None;
            for (ornament_index, ornament) in self.ornaments.iter().enumerate() {
                if used[ornament_index] || ornament.instrument != instrument {
                    continue;
                }
                let delta = (calibrated - ornament.target_ms).abs();
                if delta > association_ms {
                    continue;
                }
                let principal_actual = self
                    .expected_results
                    .iter()
                    .flatten()
                    .find(|candidate| {
                        candidate.instrument.matching_identity() == instrument
                            && candidate.expected_beat.is_some_and(|beat| {
                                (beat - ornament.principal_beat).abs() < 0.000_001
                            })
                    })
                    .and_then(|candidate| candidate.actual_timestamp_ms)
                    .unwrap_or(ornament.principal_target_ms);
                if principal_actual - calibrated < 15.0 - 0.000_001 {
                    continue;
                }
                if best.is_none_or(|(best_delta, _)| delta < best_delta) {
                    best = Some((delta, ornament_index));
                }
            }
            if let Some((_, ornament_index)) = best {
                used[ornament_index] = true;
                detected += 1;
            } else {
                kept.push(result.clone());
            }
        }
        (kept, detected)
    }
    pub(super) fn adjust_invalid_after_retime(
        &mut self,
        previous_targets: &[(Instrument, f64, f64)],
    ) {
        // Confirmed invalid hits keep the frame of their ornament while it
        // stays attached to a confirmed principal, and move with an
        // unconfirmed ornament that the retime re-anchored.
        let association_ms = (2.0 * self.config.boundaries().2).max(1.0);
        for (index, calibrated) in self.invalid_calibrated_ms.iter_mut().enumerate() {
            if !calibrated.is_finite() {
                continue;
            }
            let Some(instrument) = self
                .invalid_results
                .get(index)
                .map(|result| result.instrument.matching_identity())
            else {
                continue;
            };
            let Some((ornament_index, old_target)) = previous_targets
                .iter()
                .enumerate()
                .filter(|(_, (old_instrument, _, _))| *old_instrument == instrument)
                .min_by(|(_, left), (_, right)| {
                    (*calibrated - left.1)
                        .abs()
                        .total_cmp(&(*calibrated - right.1).abs())
                })
                .filter(|(_, (_, target, _))| (*calibrated - target).abs() <= association_ms)
            else {
                continue;
            };
            let delta = self.ornaments[ornament_index].target_ms - old_target.1;
            if delta == 0.0 {
                continue;
            }
            *calibrated += delta;
            if let Some(result) = self.invalid_results.get_mut(index) {
                result.observed_ms = result.observed_ms.map(|value| value + delta);
                result.actual_timestamp_ms = result.actual_timestamp_ms.map(|value| value + delta);
            }
        }
    }

    pub(super) fn ornament_role_evidence(
        &self,
        expected: &IncrementalExpected,
        observed: &IncrementalObserved,
        ornament_near: bool,
        _error_ms: f64,
    ) -> bool {
        let match_ms = self.config.boundaries().2;
        let following_ornament = self.ornaments.iter().any(|ornament| {
            ornament.instrument == expected.instrument
                && ornament.principal_target_ms > expected.target_ms + 0.000_001
                && ornament.target_ms > expected.target_ms + 0.000_001
                && observed.calibrated_ms < ornament.principal_target_ms
                && (observed.calibrated_ms - ornament.target_ms).abs() <= match_ms * 2.0
                && (observed.calibrated_ms - ornament.target_ms).abs()
                    < (observed.calibrated_ms - expected.target_ms).abs()
        });
        if following_ornament {
            return true;
        }
        if !ornament_near {
            return false;
        }
        let later_principal = self.observed.iter().any(|other| {
            !other.consumed
                && !other.confirmed_invalid
                && other.hit.instrument == expected.instrument
                && other.calibrated_ms > observed.calibrated_ms
                && (other.calibrated_ms - expected.target_ms).abs() <= match_ms
                && !self.expected.iter().any(|candidate| {
                    candidate.instrument == expected.instrument
                        && (candidate.target_ms - expected.target_ms).abs() > 0.000_001
                        && (other.calibrated_ms - candidate.target_ms).abs()
                            < (other.calibrated_ms - expected.target_ms).abs()
                })
        });
        let attached_ornaments = self
            .ornaments
            .iter()
            .filter(|ornament| {
                ornament.instrument == expected.instrument
                    && (ornament.principal_target_ms - expected.target_ms).abs() < 0.000_001
                    && (observed.calibrated_ms - ornament.target_ms).abs() <= match_ms * 2.0
            })
            .count();
        let cluster_strokes = self
            .observed
            .iter()
            .filter(|other| {
                !other.consumed
                    && !other.confirmed_invalid
                    && other.hit.instrument == expected.instrument
                    && (other.calibrated_ms - observed.calibrated_ms).abs() > 0.000_001
                    && self.ornaments.iter().any(|ornament| {
                        ornament.instrument == expected.instrument
                            && (ornament.principal_target_ms - expected.target_ms).abs() < 0.000_001
                            && (other.calibrated_ms - ornament.target_ms).abs() <= match_ms * 2.0
                    })
            })
            .count();
        let anchored_grace = self.observed.iter().any(|other| {
            !other.consumed
                && !other.confirmed_invalid
                && other.hit.instrument == expected.instrument
                && (other.calibrated_ms - observed.calibrated_ms).abs() > 0.000_001
                && self.ornaments.iter().any(|ornament| {
                    ornament.instrument == expected.instrument
                        && (ornament.principal_target_ms - expected.target_ms).abs() < 0.000_001
                        && ((other.calibrated_ms - ornament.target_ms).abs() <= 5.0
                            || other.hit.velocity < observed.hit.velocity)
                })
        });
        let drag_cluster = attached_ornaments >= 2
            && expected.target_ms - observed.calibrated_ms >= 15.0 - 0.000_001
            && cluster_strokes == 1
            && !anchored_grace;
        later_principal || drag_cluster
    }
}
