    fn diagnostic_sample(velocity: u8) -> DiagnosticSample {
        DiagnosticSample {
            id: 0,
            timestamp: Some(velocity as f64),
            receipt_ms: None,
            message_type: "note_on".into(),
            channel: 10,
            note: 38,
            velocity,
            raw: vec![0x99, 38, velocity],
            delivery: None,
        }
    }

    #[test]
    fn diagnostic_sample_line_preserves_message_details() {
        let sample = DiagnosticSample {
            id: 0,
            timestamp: Some(1234.567),
            receipt_ms: None,
            message_type: "cc".into(),
            channel: 10,
            note: 4,
            velocity: 90,
            raw: vec![153, 38, 100],
            delivery: None,
        };
        assert_eq!(
            sample.line(),
            "1234.567 ms · cc ch10 · note 4 · velocity 90 · raw [153, 38, 100]"
        );
    }

    #[test]
    fn diagnostic_sample_line_reports_delivery_details() {
        let sample = DiagnosticSample {
            delivery: Some(DeliveryNote {
                recovered: false,
                event_ms: 1_000.0,
                watermark_ms: 1_150.0,
                instrument: "snare",
            }),
            ..diagnostic_sample(100)
        };
        let line = sample.line();
        assert!(line.contains("⚠ quarantined snare event 1000.000 ms · watermark 1150.000 ms"));
        let recovered = DiagnosticSample {
            delivery: Some(DeliveryNote {
                recovered: true,
                event_ms: 1_030.0,
                watermark_ms: 1_150.0,
                instrument: "snare",
            }),
            ..diagnostic_sample(100)
        };
        let line = recovered.line();
        assert!(line.contains("recovered snare event 1030.000 ms · watermark 1150.000 ms"));
        assert!(!line.contains("quarantined"));
    }

    #[test]
    fn diagnostic_sample_line_reports_receipt_delay_and_foreign_domain() {
        // A wrapper stamp near its receipt time stays unflagged.
        let sample = DiagnosticSample {
            id: 0,
            timestamp: Some(1234.0),
            receipt_ms: Some(1234.25),
            message_type: "note_off".into(),
            channel: 10,
            note: 38,
            velocity: 0,
            raw: vec![137, 38, 0],
            delivery: None,
        };
        assert_eq!(
            sample.line(),
            "1234.000 ms · note_off ch10 · note 38 · velocity 0 · raw [137, 38, 0] · Δreceipt +0.250 ms"
        );
        // An epoch-like stamp sits in a foreign time domain and is flagged.
        let epoch_sample = DiagnosticSample {
            timestamp: Some(1_765_000_000_000.0),
            receipt_ms: Some(1234.25),
            ..sample.clone()
        };
        assert!(
            epoch_sample
                .line()
                .contains("Δreceipt -1764999998765.750 ms")
        );
        assert!(epoch_sample.line().contains("⚠ stamp-domain"));
        // A missing wrapper stamp is surfaced instead of masquerading as 0 ms.
        let missing = DiagnosticSample {
            timestamp: None,
            receipt_ms: Some(1234.25),
            ..sample
        };
        assert!(missing.line().starts_with("stamp missing · note_off"));
    }

    #[test]
    fn wrapper_stamp_domain_classification_matches_the_wrapper_contract() {
        assert_eq!(
            wrapper_stamp_domain(Some(1200.0), Some(1200.5)),
            StampDomain::InDomain
        );
        // Epoch-like native stamp, far ahead of the performance clock.
        assert_eq!(
            wrapper_stamp_domain(Some(1_765_000_000_000.0), Some(1200.5)),
            StampDomain::Foreign
        );
        // A stamp far behind the receipt clock is also a foreign domain, and
        // scoring must not silently re-time such events.
        assert_eq!(
            wrapper_stamp_domain(Some(-120_001.0), Some(0.0)),
            StampDomain::Foreign
        );
        assert_eq!(
            wrapper_stamp_domain(Some(f64::NAN), Some(1200.5)),
            StampDomain::NonFinite
        );
        assert_eq!(
            wrapper_stamp_domain(None, Some(1200.5)),
            StampDomain::Missing
        );
        assert_eq!(
            wrapper_stamp_domain(Some(1200.0), None),
            StampDomain::Unknown
        );
    }

    #[test]
    fn stamp_audit_summary_detects_nonmonotonic_stamps_bursts_and_max_delay() {
        let samples = vec![
            // In-order stamp, no delay.
            DiagnosticSample {
                id: 0,
                timestamp: Some(100.0),
                receipt_ms: Some(100.2),
                message_type: "note_on".into(),
                channel: 10,
                note: 38,
                velocity: 90,
                raw: vec![],
                delivery: None,
            },
            // Burst member: delivered within 1 ms of the previous receipt.
            DiagnosticSample {
                id: 1,
                timestamp: Some(100.1),
                receipt_ms: Some(100.3),
                message_type: "note_off".into(),
                channel: 10,
                note: 38,
                velocity: 0,
                raw: vec![],
                delivery: None,
            },
            // Burst member with a backwards wrapper stamp.
            DiagnosticSample {
                id: 2,
                timestamp: Some(99.0),
                receipt_ms: Some(100.4),
                message_type: "cc".into(),
                channel: 10,
                note: 4,
                velocity: 90,
                raw: vec![],
                delivery: None,
            },
            // Separate delivery, foreign epoch-like domain.
            DiagnosticSample {
                id: 3,
                timestamp: Some(1_765_000_000_000.0),
                receipt_ms: Some(101.6),
                message_type: "cc".into(),
                channel: 10,
                note: 7,
                velocity: 90,
                raw: vec![],
                delivery: None,
            },
            // Missing wrapper stamp.
            DiagnosticSample {
                id: 4,
                timestamp: None,
                receipt_ms: Some(102.0),
                message_type: "cc".into(),
                channel: 10,
                note: 9,
                velocity: 90,
                raw: vec![],
                delivery: None,
            },
        ];
        let summary = stamp_audit_summary(&samples);
        assert_eq!(summary.samples, 5);
        assert_eq!(summary.missing_stamps, 1);
        assert_eq!(summary.non_finite_stamps, 0);
        assert_eq!(summary.foreign_domain_stamps, 1);
        assert_eq!(summary.nonmonotonic_stamps, 1);
        assert_eq!(summary.burst_runs, 2);
        assert_eq!(summary.largest_burst, 3);
        assert_eq!(summary.max_receipt_delay_ms, Some(100.4 - 99.0));
    }

    #[test]
    fn format_stamp_audit_line_records_wrapper_version_and_metrics() {
        let line = format_stamp_audit_line(
            Some("3.3.1"),
            Some(StampAuditSummary {
                samples: 12,
                missing_stamps: 1,
                non_finite_stamps: 0,
                foreign_domain_stamps: 2,
                nonmonotonic_stamps: 1,
                burst_runs: 3,
                largest_burst: 5,
                max_receipt_delay_ms: Some(4.213),
                recovered: 0,
                quarantined: 0,
            }),
        );
        assert_eq!(
            line,
            "WebMidi.js 3.3.1 · 12 stamps · missing 1 · non-finite 0 · foreign-domain 2 · nonmonotonic 1 · bursts 3 (max 5) · max Δreceipt +4.213 ms"
        );
        assert_eq!(
            format_stamp_audit_line(None, None),
            "wrapper version unknown · stamp audit unavailable"
        );
    }

    #[test]
    fn publish_ring_snapshot_sets_the_list_and_its_audit_from_the_same_window() {
        let diagnostics = RwSignal::new(Vec::<DiagnosticEntry>::new());
        let stamp_audit = RwSignal::new(None::<StampAuditSummary>);
        let mut ring = VecDeque::new();
        ring.push_back(diagnostic_sample(90));
        publish_ring_snapshot(&diagnostics, &stamp_audit, &mut ring);
        let entries = diagnostics.get_untracked();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].line, ring.front().expect("sample").line());
        let summary = stamp_audit.get_untracked().expect("audit summary");
        assert_eq!(summary.samples, 1);
        assert_eq!(summary.max_receipt_delay_ms, None);
    }

    #[test]
    fn diagnostics_ring_is_bounded_and_keeps_the_newest_messages() {
        let mut ring = VecDeque::new();
        let next_id = Cell::new(0u64);
        for velocity in 1..=15u8 {
            push_diagnostic_sample(&mut ring, &next_id, diagnostic_sample(velocity));
        }
        assert_eq!(ring.len(), DIAGNOSTICS_RING_LEN);
        // The newest sample is last in the ring and first in the visible list.
        assert_eq!(ring.back().expect("newest sample").velocity, 15);
        assert_eq!(ring.front().expect("oldest sample").velocity, 4);
        let entries = diagnostics_entries_from_ring(&ring);
        assert_eq!(entries.len(), DIAGNOSTICS_RING_LEN);
        assert_eq!(entries[0].line, ring.back().expect("newest sample").line());
        assert_eq!(
            entries[DIAGNOSTICS_RING_LEN - 1].line,
            ring.front().expect("oldest sample").line()
        );
        // Keys are unique and strictly decreasing, so a keyed list only
        // inserts the newest row and removes the oldest one on each update.
        assert!(entries.windows(2).all(|pair| pair[0].id > pair[1].id));
        let unique_ids: HashSet<u64> = entries.iter().map(|entry| entry.id).collect();
        assert_eq!(unique_ids.len(), DIAGNOSTICS_RING_LEN);
    }

    #[test]
    fn diagnostics_ring_retains_hidden_traffic_for_a_reopening_view() {
        // Messages that arrive while every diagnostics view is hidden are
        // still retained in the ring, so a view that opens later shows them.
        let mut ring = VecDeque::new();
        let next_id = Cell::new(0u64);
        push_diagnostic_sample(&mut ring, &next_id, diagnostic_sample(7));
        push_diagnostic_sample(&mut ring, &next_id, diagnostic_sample(112));
        let entries = diagnostics_entries_from_ring(&ring);
        assert!(entries[0].line.contains("velocity 112"));
        assert!(entries[1].line.contains("velocity 7"));
    }

    /// Characterisation for the bounded ring: at capacity + 1 the evicted
    /// sample contributes neither a visible row nor audit counts, and the
    /// keyed list and stamp audit describe exactly the same retained window.
    #[test]
    fn diagnostics_ring_eviction_drops_the_sample_from_rows_and_audit_alike() {
        let mut ring = VecDeque::new();
        let next_id = Cell::new(0u64);
        // The first sample would show up in both projections if it were
        // retained: a foreign stamp domain plus a quarantined delivery.
        push_diagnostic_sample(
            &mut ring,
            &next_id,
            DiagnosticSample {
                id: 0,
                timestamp: Some(0.0),
                receipt_ms: Some(FOREIGN_STAMP_DOMAIN_MS + 1.0),
                message_type: "note_on".into(),
                channel: 10,
                note: 38,
                velocity: 1,
                raw: vec![0x99, 38, 1],
                delivery: Some(DeliveryNote {
                    recovered: false,
                    event_ms: 0.0,
                    watermark_ms: 1.0,
                    instrument: "snare",
                }),
            },
        );
        for velocity in 2..=DIAGNOSTICS_RING_LEN as u8 + 1 {
            push_diagnostic_sample(&mut ring, &next_id, diagnostic_sample(velocity));
        }
        assert_eq!(ring.len(), DIAGNOSTICS_RING_LEN);
        let entries = diagnostics_entries_from_ring(&ring);
        let summary = stamp_audit_summary(ring.make_contiguous());
        // The evicted sample left no row behind...
        assert_eq!(entries.len(), DIAGNOSTICS_RING_LEN);
        assert!(entries.iter().all(|entry| entry.id != 0));
        // ...and no audit counts either.
        assert_eq!(summary.samples, DIAGNOSTICS_RING_LEN);
        assert_eq!(summary.foreign_domain_stamps, 0);
        assert_eq!(summary.quarantined, 0);
        // Both projections describe the same window: the visible rows are the
        // ring's retained samples, newest first.
        let expected: Vec<String> = ring.iter().rev().map(DiagnosticSample::line).collect();
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.line.clone())
                .collect::<Vec<_>>(),
            expected
        );
    }
