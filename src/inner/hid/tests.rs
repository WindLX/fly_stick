//! Synthetic capabilities exercise the same resolver used by the Win32 reader.
//! No USB device, Windows SDK or desktop session is needed for these tests.
use super::*;
use crate::inner::joystick::JoystickEvents;

fn scalar(usage: u16, index: u16, bits: u16, max: i32) -> Field {
    Field {
        page: 1,
        first: usage,
        last: usage,
        index,
        report: 0,
        collection: 0,
        value: Some(Value {
            bits,
            min: 0,
            max,
            has_null: false,
        }),
    }
}

#[test]
fn descriptor_order_is_not_gameinput_order() {
    let desc: DeviceDescription = toml::from_str(include_str!(
        "../../../devices/windows/Thrustmaster/t16000m.toml"
    ))
    .unwrap();
    desc.validate().unwrap();
    let mut frame = Frame::new([4, 16, 1]).unwrap();
    frame.validate_codes(&desc).unwrap();
    let mut pov = scalar(57, 16, 4, 7);
    pov.value.as_mut().unwrap().has_null = true;
    let fields = [
        Field {
            page: 9,
            first: 1,
            last: 16,
            index: 0,
            value: None,
            ..pov
        },
        pov,
        scalar(48, 17, 14, 16383),
        scalar(49, 18, 14, 16383),
        scalar(54, 19, 8, 255),
        scalar(53, 20, 8, 255),
    ];
    // Captured at rest: Slider precedes Rz in HID, not in GameInput.
    let mut calls = Vec::new();
    populate(&mut frame, &desc, &fields, |report| {
        calls.push(report);
        Ok(BTreeMap::from([
            (16, 15),
            (17, 8378),
            (18, 8192),
            (19, 0),
            (20, 128),
        ]))
    })
    .unwrap();
    assert_eq!(calls, [0]);
    let mut state = desc.build_state();
    frame.seed(&mut state);
    for (code, v) in [(0, 0.02276754), (1, 0.000061), (2, 0.00392163), (3, -1.)] {
        assert!((state.axes[&code] - v).abs() < 1e-6);
    }
    assert!(state.hats.values().all(|&v| v == 0));
    assert!(state.buttons.values().all(|&v| v == 0));
}

#[test]
fn signed_axis_button_range_and_four_way_switch_share_two_reports() {
    let desc: DeviceDescription = toml::from_str(
        r#"
        axes=[{code=1,hid_usage=[2,90],hid_report_id=2,hid_collection=9},{code=0}]
        buttons=[{code=0,hid_usage=[9,5]},{code=1,hid_usage=[9,6]}]
        hats=[{code=0,hid_usage=[1,57]},{code=1,hid_usage=[1,57]}]
    "#,
    )
    .unwrap();
    let axis = Field {
        report: 2,
        collection: 9,
        page: 2,
        value: Some(Value {
            bits: 12,
            min: -2048,
            max: 2047,
            has_null: false,
        }),
        ..scalar(90, 6, 12, 2047)
    };
    let fields = [
        axis,
        Field {
            collection: 10,
            ..axis
        },
        Field { report: 1, ..axis },
        Field {
            report: 4,
            page: 9,
            first: 4,
            last: 8,
            index: 12,
            value: None,
            ..axis
        },
        Field {
            report: 4,
            ..scalar(57, 3, 2, 3)
        },
    ];
    let mut frame = Frame::new([2, 2, 1]).unwrap();
    let mut calls = Vec::new();
    populate(&mut frame, &desc, &fields, |id| {
        calls.push(id);
        Ok(match id {
            2 => BTreeMap::from([(6, 0x800)]),
            4 => BTreeMap::from([(13, 1), (3, 3)]),
            _ => panic!("unrequested report"),
        })
    })
    .unwrap();
    assert_eq!(calls, [2, 4]);
    let mut state = desc.build_state();
    frame.seed(&mut state);
    assert_eq!(state.axes[&0], 0.);
    assert_eq!(state.axes[&1], -1.);
    assert_eq!(frame.buttons, [1, 0]);
    assert_eq!((state.hats[&0], state.hats[&1]), (-1, 0));
    let mut events = JoystickEvents::default();
    frame.append(&frame, &mut events).unwrap();
    assert!(events.button_events.is_empty());
    assert!(events.delta.axes.is_empty());
}

#[test]
fn missing_ambiguous_and_failed_reads_do_not_become_default_values() {
    let desc: DeviceDescription = toml::from_str("axes=[{code=0,hid_usage=[1,48]}]").unwrap();
    let mut frame = Frame::new([1, 0, 0]).unwrap();
    let axis = scalar(48, 1, 8, 255);
    for fields in [vec![], vec![axis, axis]] {
        let error =
            populate(&mut frame, &desc, &fields, |_| panic!("unresolved mapping")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }
    assert!(populate(&mut frame, &desc, &[axis], |_| Ok(BTreeMap::new())).is_err());
    let error = populate(&mut frame, &desc, &[axis], |_| {
        Err(io::ErrorKind::PermissionDenied.into())
    })
    .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
}

#[test]
fn profile_without_hid_never_opens_a_report() {
    let mut frame = Frame::new([1, 0, 0]).unwrap();
    let desc: DeviceDescription = toml::from_str("axes=[{code=0}]").unwrap();
    populate(&mut frame, &desc, &[], |_| panic!("unexpected HID access")).unwrap();
    assert_eq!(frame.axes, [0.5]);
}
