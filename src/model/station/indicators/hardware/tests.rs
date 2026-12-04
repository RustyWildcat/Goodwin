use super::*;

fn fixture() -> (tempfile::TempDir, Hardware) {
    let dir = tempfile::tempdir().unwrap();
    let ring = dir.path().join("fb0");
    fs::write(&ring, [3; RING_PIXELS * 3]).unwrap();
    let segments = (0..SEGMENTS)
        .map(|index| {
            let path = dir.path().join(index.to_string());
            fs::write(&path, b"64\n").unwrap();
            Segment { path, max: 255 }
        })
        .collect::<Vec<_>>();
    (
        dir,
        Hardware {
            ring: RingDevice::Framebuffer(ring),
            logo: None,
            segments,
        },
    )
}

fn write_clock(segments: &[Segment], frame: &[u8]) {
    assert_eq!(segments.len(), frame.len());
    for (segment, &value) in segments.iter().zip(frame) {
        set_brightness(&segment.path, value).unwrap();
    }
}

#[test]
fn ring_and_logo_restore_independent_frames_and_respect_a_new_logo_frame() {
    let (dir, mut hardware) = fixture();
    let logo = dir.path().join("fb1");
    let original = [9; LOGO_PIXELS * 3];
    fs::write(&logo, original).unwrap();
    hardware.logo = Some(logo.clone());
    let frame = Frame {
        ring: [12; RING_PIXELS * 3],
        clock: [128; SEGMENTS],
    };
    {
        let mut lights = hardware.begin();
        lights.show(&frame);
        assert_eq!(fs::read(&logo).unwrap(), [12; LOGO_PIXELS * 3]);
        assert_eq!(fs::read(dir.path().join("fb0")).unwrap(), frame.ring);
    }
    assert_eq!(fs::read(&logo).unwrap(), original);
    let mut lights = hardware.begin();
    lights.show(&frame);
    let firmware_logo = [25; LOGO_PIXELS * 3];
    fs::write(&logo, firmware_logo).unwrap();
    lights.show(&Frame {
        ring: [18; RING_PIXELS * 3],
        ..frame
    });
    assert_eq!(
        fs::read(dir.path().join("fb0")).unwrap(),
        [18; RING_PIXELS * 3]
    );
    drop(lights);
    assert_eq!(fs::read(&logo).unwrap(), firmware_logo);
    assert_eq!(
        fs::read(dir.path().join("fb0")).unwrap(),
        [3; RING_PIXELS * 3]
    );
}

#[test]
fn sysfs_ring_restores_each_channel_and_yields_to_a_firmware_redraw() {
    let dir = tempfile::tempdir().unwrap();
    let channels: [_; RING_PIXELS * 3] = std::array::from_fn(|i| {
        let led = dir.path().join(i.to_string());
        fs::create_dir(&led).unwrap();
        fs::write(led.join("trigger"), "none [ledfb-ring]\n").unwrap();
        let path = led.join("brightness");
        set_fixture_brightness(&path, i as u8);
        Segment { path, max: 127 }
    });
    let native = read_leds::<{ RING_PIXELS * 3 }>(&channels).unwrap();
    let colors = std::array::from_fn(|i| [32, 64, 128][i % 3]);
    {
        let mut ring = SysfsRing::open(&channels).unwrap();
        assert!(ring.show(&colors));
        assert_eq!(
            read_leds(&channels).unwrap(),
            colors.map(|v| (u16::from(v) * 127 / 255) as u8)
        );
    }
    assert_eq!(read_leds(&channels), Some(native));
    for channel in &channels {
        assert_eq!(
            fs::read_to_string(channel.path.with_file_name("trigger"))
                .unwrap()
                .trim(),
            "ledfb-ring"
        );
    }

    let mut ring = SysfsRing::open(&channels).unwrap();
    assert!(ring.show(&colors));
    for channel in &channels {
        set_brightness(&channel.path, 10).unwrap();
    }
    assert!(!ring.show(&[0; RING_PIXELS * 3]));
    drop(ring);
    assert_eq!(read_leds(&channels), Some([10; RING_PIXELS * 3]));
}

fn set_fixture_brightness(path: &Path, value: u8) {
    fs::write(path, format!("{value}\n")).unwrap();
}

#[cfg(all(unix, goodwin_model = "lite"))]
#[test]
fn lite_claims_only_a_complete_three_pixel_ring() {
    let dir = tempfile::tempdir().unwrap();
    let detect = crate::model::lite::MODEL.hardware;
    for pixel in 1..=3 {
        for color in ["red", "green", "blue"] {
            let led = dir.path().join(format!("micro:{color}:ring{pixel}"));
            fs::create_dir(&led).unwrap();
            set_fixture_brightness(&led.join("max_brightness"), 255);
            set_fixture_brightness(&led.join("brightness"), pixel);
            fs::write(led.join("trigger"), "[none]").unwrap();
        }
        assert_eq!(detect(dir.path()).is_some(), pixel == 3);
    }
    let hardware = detect(dir.path()).unwrap();
    assert_eq!(hardware.ring_indicators(), &["ring"]);
    assert!(hardware.begin().ring.is_some());
}

#[cfg(unix)]
fn add_led(root: &Path, name: String) {
    let path = root.join(name);
    fs::create_dir(&path).unwrap();
    set_fixture_brightness(&path.join("brightness"), 0);
    set_fixture_brightness(&path.join("max_brightness"), 255);
    fs::write(path.join("trigger"), "[none]").unwrap();
}

#[cfg(all(unix, any(goodwin_model = "lite2", goodwin_model = "lite2nc")))]
#[test]
fn lite2_restores_all_native_clock_segments_and_the_clockless_model_ignores_them() {
    let dir = tempfile::tempdir().unwrap();
    let leds = dir.path();
    for pixel in 1..=3 {
        for color in ["red", "green", "blue"] {
            add_led(leds, format!("plum:{color}:ring{pixel}"));
        }
    }
    for digit in 0..4 {
        for letter in 'A'..='G' {
            add_led(leds, format!("plum:white:clock{letter}{digit}"));
        }
    }
    for symbol in ["DEGREE", "DH", "DL", "DM", "H0", "H1", "H2", "H3"] {
        add_led(leds, format!("plum:white:clock{symbol}"));
    }
    let hardware = (crate::model::lite2::MODEL.hardware)(leds).unwrap();
    let before: [u8; 36] = std::array::from_fn(|i| (i + 1) as u8);
    write_clock(&hardware.segments, &before);
    {
        let mut lights = hardware.begin();
        lights.show(&Frame {
            ring: [0; RING_PIXELS * 3],
            clock: [0; SEGMENTS],
        });
        assert_eq!(read_leds(&hardware.segments), Some([0; 36]));
    }
    assert_eq!(read_leds(&hardware.segments), Some(before));
    let clockless = (crate::model::lite2nc::MODEL.hardware)(leds).unwrap();
    assert_eq!(clockless.ring_indicators(), &["ring"]);
    assert!(clockless.begin().clock.is_none());
}

#[cfg(all(unix, goodwin_model = "mini3pro"))]
#[test]
fn pickle_recognizes_native_clock_names_and_checks_both_framebuffer_layouts() {
    let dir = tempfile::tempdir().unwrap();
    let leds = dir.path().join("leds");
    fs::create_dir(&leds).unwrap();
    for name in ["pickle:red:ring0", "pickle:red:logo0"] {
        add_led(&leds, name.into());
    }
    for digit in 0..4 {
        for letter in 'A'..='G' {
            add_led(&leds, format!("pickle:white:clock{letter}{digit}"));
        }
    }
    for symbol in ["DEGREE", "DH", "DL", "DM"] {
        add_led(&leds, format!("pickle:white:clock{symbol}"));
    }
    let graphics = dir.path().join("graphics");
    for (device, name, size, stride) in
        [("fb0", "ring", "16,1", "48"), ("fb1", "logo", "6,1", "18")]
    {
        let fb = graphics.join(device);
        fs::create_dir_all(&fb).unwrap();
        for (attr, value) in [
            ("name", name),
            ("virtual_size", size),
            ("stride", stride),
            ("bits_per_pixel", "24"),
        ] {
            fs::write(fb.join(attr), value).unwrap();
        }
    }
    let detect = crate::model::mini3pro::MODEL.hardware;
    let hardware = detect(&leds).unwrap();
    assert_eq!(hardware.segments.len(), 32);
    assert_eq!(hardware.ring_indicators(), &["ring", "logo", "clock"]);
    fs::write(graphics.join("fb0/name"), "logo").unwrap();
    assert!(detect(&leds).is_none());
    fs::write(graphics.join("fb0/name"), "ring").unwrap();
    fs::write(graphics.join("fb1/stride"), "48").unwrap();
    assert!(detect(&leds).is_none());
}

#[cfg(unix)]
#[test]
fn clockless_model_ignores_clock_segments_even_when_they_are_present() {
    let dir = tempfile::tempdir().unwrap();
    let leds = dir.path();
    for i in 1..=6 {
        for color in ["red", "green", "blue"] {
            add_led(leds, format!("mini2:{color}:ring{i}"));
        }
    }
    for digit in 1..=4 {
        for letter in 'A'..='G' {
            add_led(leds, format!("mini2:white:clock{letter}{digit}"));
        }
    }
    for symbol in ["DEGREE", "PLUS1", "PLUS2", "MINUS"] {
        add_led(leds, format!("mini2:white:clock{symbol}"));
    }
    let with_clock = (crate::model::mini2::MODEL.hardware)(dir.path()).unwrap();
    assert_eq!(with_clock.ring_indicators(), &["ring", "clock"]);
    assert!(with_clock.begin().clock.is_some());
    let clockless = (crate::model::mini2nc::MODEL.hardware)(dir.path()).unwrap();
    assert_eq!(clockless.ring_indicators(), &["ring"]);
    assert!(clockless.begin().clock.is_none());
}

#[test]
fn restoring_indicators_preserves_new_writes_from_the_station() {
    let (dir, hardware) = fixture();
    let frame = Frame {
        ring: [12; RING_PIXELS * 3],
        clock: [128; SEGMENTS],
    };
    {
        let mut lights = hardware.begin();
        lights.show(&frame);
        assert_eq!(fs::read(dir.path().join("fb0")).unwrap(), frame.ring);
        assert_eq!(brightness(&hardware.segments[0].path), Some(32));
    }
    assert_eq!(
        fs::read(dir.path().join("fb0")).unwrap(),
        [3; RING_PIXELS * 3]
    );
    assert_eq!(brightness(&hardware.segments[0].path), Some(64));

    let mut lights = hardware.begin();
    lights.show(&frame);
    let native_ring = [24; RING_PIXELS * 3];
    fs::write(dir.path().join("fb0"), native_ring).unwrap();
    let native_display = [20; SEGMENTS];
    write_clock(&hardware.segments, &native_display);
    lights.show(&frame);
    assert_eq!(fs::read(dir.path().join("fb0")).unwrap(), native_ring);
    assert_eq!(
        read_leds::<SEGMENTS>(&hardware.segments),
        Some(native_display)
    );
}

#[test]
fn clock_redraw_waits_for_a_complete_frame_before_resuming_the_face() {
    let (_dir, hardware) = fixture();
    let segments: &[_; SEGMENTS] = hardware.segments.as_slice().try_into().unwrap();
    let mut clock = Clock::open(segments).unwrap();
    let mut eyes = [0; SEGMENTS];
    eyes[0] = 255;
    eyes[21] = 255;
    let now = Instant::now();
    assert!(clock.show(&eyes, now));
    let face = read_leds(segments).unwrap();

    let mut latest_time = [0; SEGMENTS];
    latest_time[1] = 64;
    latest_time[9] = 79;
    let redraw_started = now + CLOCK_READBACK * 2;
    write_clock(&segments[..7], &latest_time[..7]);
    assert!(clock.show(&eyes, redraw_started));
    let partial = read_leds::<SEGMENTS>(segments);
    assert_ne!(partial, Some(face));
    assert!(clock.show(&eyes, redraw_started + CLOCK_SETTLE / 2));
    assert_eq!(read_leds(segments), partial);

    let redraw_finished = redraw_started + CLOCK_SETTLE;
    write_clock(&segments[7..], &latest_time[7..]);
    assert!(clock.show(&eyes, redraw_finished));
    assert_eq!(read_leds(segments), Some(latest_time));
    assert!(clock.show(&eyes, redraw_finished + CLOCK_SETTLE));
    assert_eq!(read_leds(segments), Some(face));

    drop(clock);
    assert_eq!(read_leds(segments), Some(latest_time));
}

#[test]
fn finishing_during_a_native_redraw_leaves_the_new_clock_frame_intact() {
    let (_dir, hardware) = fixture();
    let segments: &[_; SEGMENTS] = hardware.segments.as_slice().try_into().unwrap();
    let mut clock = Clock::open(segments).unwrap();
    let mut eyes = [0; SEGMENTS];
    eyes[0] = 255;
    assert!(clock.show(&eyes, Instant::now()));

    let mut native = [0; SEGMENTS];
    native[1] = 64;
    native[21] = 64;
    write_clock(segments, &native);
    drop(clock);

    assert_eq!(read_leds(segments), Some(native));
}

#[test]
fn a_native_ring_clear_does_not_end_the_active_display() {
    let (dir, hardware) = fixture();
    let frame = Frame {
        ring: [12; RING_PIXELS * 3],
        clock: [128; SEGMENTS],
    };
    let mut lights = hardware.begin();
    lights.show(&frame);
    fs::write(dir.path().join("fb0"), [0; RING_PIXELS * 3]).unwrap();
    lights.show(&frame);
    assert_eq!(fs::read(dir.path().join("fb0")).unwrap(), frame.ring);
    assert_eq!(brightness(&hardware.segments[0].path), Some(32));

    drop(lights);
    assert_eq!(
        fs::read(dir.path().join("fb0")).unwrap(),
        [0; RING_PIXELS * 3]
    );
    assert_eq!(brightness(&hardware.segments[0].path), Some(64));
}
